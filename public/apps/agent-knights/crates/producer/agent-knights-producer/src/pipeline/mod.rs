//! End-to-end POC manga stage composition and artifact output.
//!
//! Wires `canon` -> `story` -> optional `storyboard` / `art` -> `qa` and dumps
//! pretty JSON + markdown into the run's output directory. Never reads
//! simulator runtime state.

use std::{
    fs,
    path::{Path, PathBuf},
};

use agent_knights_artifacts::{ArtBible, CanonLedger, MangaScript, PanelPrompts, QaReport, StoryTreatment, Storyboard};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;

use crate::{
    art,
    artgen::{self, DEFAULT_IMAGE_PARALLELISM, ModelArtOptions, ModelArtOutput},
    canon::{self, CanonOptions},
    cards::{self, CardReferenceOptions},
    google_image::GoogleImageClient,
    qa::{self, QaInputs},
    story, storyboard,
};

#[derive(Clone, Debug)]
pub struct MangaStageOptions {
    pub archive_dir: PathBuf,
    pub out_dir: PathBuf,
    pub directors_cut: bool,
    pub page_budget: u32,
    pub include_storyboard: bool,
    pub include_art: bool,
    /// Recorded in `run.json` for a reproducible run summary; preview rendering
    /// itself is executed by the CLI composition root after the stages.
    pub render_preview: bool,
    /// Optional local Scryfall oracle-cards catalog for card art references.
    pub cards_json: Option<PathBuf>,
    /// Query Scryfall printings preferring in-universe versions when online.
    pub fetch_in_universe_card_refs: bool,
    /// Recorded in `run.json`; the model-art stage is run by the CLI.
    pub generate_art: bool,
    pub image_provider: String,
    pub image_model: String,
    pub force_art: bool,
}

pub struct MangaStageOutput {
    pub canon: CanonLedger,
    pub treatment: StoryTreatment,
    pub script: MangaScript,
    pub storyboard: Option<Storyboard>,
    pub art_bible: Option<ArtBible>,
    pub prompts: Option<PanelPrompts>,
    pub qa: QaReport,
}

/// Optional model-art stage options (writes manifests/images inside `out_dir`).
#[derive(Clone, Debug)]
pub struct ModelArtStageOptions {
    pub out_dir: PathBuf,
    pub force: bool,
}

/// Run the Google image stage over already-built art prompts and persist images
/// plus manifests. Kept here so the CLI stays a thin flag/exit-code shell.
pub fn generate_model_art_stage(
    output: &MangaStageOutput,
    api_key: &str,
    image_model: &str,
    options: &ModelArtStageOptions,
) -> Result<ModelArtOutput> {
    let art_bible = output.art_bible.as_ref().context("image generation requires an art bible")?;
    let prompts = output.prompts.as_ref().context("image generation requires panel prompts")?;
    let client = GoogleImageClient::new(api_key, image_model)?;
    let art_options = ModelArtOptions {
        out_dir: options.out_dir.clone(),
        force: options.force,
        parallel: DEFAULT_IMAGE_PARALLELISM,
    };
    artgen::generate_manga_art(art_bible, prompts, &client, &art_options)
}

/// Run the POC manga stages and return every intermediate artifact.
///
/// QA failures are not treated as errors here: the report rides along in
/// [`MangaStageOutput::qa`] so callers can still write and inspect the
/// artifacts. The CLI is responsible for exiting nonzero on a failed QA.
pub fn run_manga_stages(options: &MangaStageOptions) -> Result<MangaStageOutput> {
    let canon = canon::load_archive_canon(
        &options.archive_dir,
        &CanonOptions {
            directors_cut: options.directors_cut,
        },
    )
    .with_context(|| format!("load canon from {}", options.archive_dir.display()))?;
    let treatment = story::build_treatment(&canon, options.page_budget);
    let script = story::build_manga_script(&canon, &treatment);

    let storyboard = if options.include_storyboard || options.include_art {
        Some(storyboard::build_storyboard(&script))
    } else {
        None
    };

    let (art_bible, prompts) = if options.include_art {
        let card_references = cards::resolve_card_references(
            &canon,
            &CardReferenceOptions {
                cards_json: options.cards_json.clone(),
                fetch_in_universe: options.fetch_in_universe_card_refs,
            },
        )?;
        let art_bible = art::build_art_bible_with_card_references(&canon, card_references);
        let prompts = art::build_panel_prompts(
            &canon,
            &script,
            storyboard.as_ref().context("art stage requires a storyboard")?,
            &art_bible,
        );
        (Some(art_bible), Some(prompts))
    } else {
        (None, None)
    };

    let qa = qa::run_qa(&QaInputs {
        canon: &canon,
        treatment: &treatment,
        script: &script,
        storyboard: storyboard.as_ref(),
        prompts: prompts.as_ref(),
    });

    Ok(MangaStageOutput {
        canon,
        treatment,
        script,
        storyboard,
        art_bible,
        prompts,
        qa,
    })
}

/// Write all stage artifacts into `options.out_dir`, regardless of QA outcome,
/// returning the written file names (relative to `out_dir`).
pub fn write_stage_artifacts(options: &MangaStageOptions, output: &MangaStageOutput) -> Result<Vec<String>> {
    let out_dir = &options.out_dir;
    fs::create_dir_all(out_dir).with_context(|| format!("create output directory {}", out_dir.display()))?;
    let mut written = Vec::new();

    write_json(out_dir, "canon.json", &output.canon, &mut written)?;
    write_text(out_dir, "canon.md", &canon::canon_markdown(&output.canon), &mut written)?;
    write_json(out_dir, "treatment.json", &output.treatment, &mut written)?;
    write_text(
        out_dir,
        "treatment.md",
        &story::treatment_markdown(&output.treatment),
        &mut written,
    )?;
    write_json(out_dir, "script.json", &output.script, &mut written)?;
    write_text(out_dir, "script.md", &story::script_markdown(&output.script), &mut written)?;

    if let Some(storyboard) = &output.storyboard {
        write_json(out_dir, "storyboard.json", storyboard, &mut written)?;
    }
    if let Some(art_bible) = &output.art_bible {
        write_json(out_dir, "art-bible.json", art_bible, &mut written)?;
    }
    if let Some(prompts) = &output.prompts {
        write_json(out_dir, "prompts.json", prompts, &mut written)?;
    }

    write_json(out_dir, "qa-report.json", &output.qa, &mut written)?;

    let panel_count: usize = output.script.scenes.iter().map(|scene| scene.panels.len()).sum();
    let page_count = output.storyboard.as_ref().map(|storyboard| storyboard.pages.len());
    let run_summary = json!({
        "game_id": output.canon.game_id,
        "cut": output.canon.cut,
        "page_budget": options.page_budget,
        "flags": {
            "directors_cut": options.directors_cut,
            "include_storyboard": options.include_storyboard,
            "include_art": options.include_art,
            "render_preview": options.render_preview,
            "fetch_in_universe_card_refs": options.fetch_in_universe_card_refs,
            "generate_art": options.generate_art,
            "image_provider": options.image_provider,
            "image_model": options.image_model,
            "force_art": options.force_art,
        },
        "counts": {
            "beats": output.canon.beats.len(),
            "selected_beats": output.treatment.selected_beat_ids.len(),
            "panels": panel_count,
            "pages": page_count,
        },
        "qa_passed": output.qa.passed,
    });
    write_json(out_dir, "run.json", &run_summary, &mut written)?;

    Ok(written)
}

fn write_json<T: Serialize>(out_dir: &Path, file_name: &str, value: &T, written: &mut Vec<String>) -> Result<()> {
    let json = serde_json::to_string_pretty(value).with_context(|| format!("serialize {file_name}"))?;
    write_text(out_dir, file_name, &format!("{json}\n"), written)
}

fn write_text(out_dir: &Path, file_name: &str, text: &str, written: &mut Vec<String>) -> Result<()> {
    let path = out_dir.join(file_name);
    fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    written.push(file_name.to_owned());
    Ok(())
}
