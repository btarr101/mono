use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use agent_knights_artifacts::{
    ArtBible, CanonLedger, CutMode, FactClass, MangaScript, PanelPrompts, QaReport, StoryTreatment, Storyboard, VisibilityChannel,
};
use agent_knights_producer::pipeline::{MangaStageOptions, MangaStageOutput, run_manga_stages, write_stage_artifacts};
use serde_json::Value;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("agent-knights-manga-{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path { &self.0 }
}

impl Drop for TempDir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn archive_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/history/game-warlord-broker-sentinel-instigator")
}

fn options(out_dir: &Path, directors_cut: bool, include_storyboard: bool, include_art: bool) -> MangaStageOptions {
    MangaStageOptions {
        archive_dir: archive_dir(),
        out_dir: out_dir.to_path_buf(),
        directors_cut,
        page_budget: 16,
        include_storyboard,
        include_art,
        render_preview: include_art,
        cards_json: None,
        fetch_in_universe_card_refs: false,
        generate_art: false,
        image_provider: "google".to_owned(),
        image_model: "gemini-3.1-flash-image".to_owned(),
        force_art: false,
    }
}

fn read_json<T: serde::de::DeserializeOwned>(out_dir: &Path, file_name: &str) -> T {
    let text = fs::read_to_string(out_dir.join(file_name)).unwrap_or_else(|error| panic!("read {file_name}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {file_name}: {error}"))
}

fn assert_qa_passed(output: &MangaStageOutput) {
    let failed = output
        .qa
        .checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| format!("{}: {}", check.id, check.message))
        .collect::<Vec<_>>();
    assert!(output.qa.passed, "QA failed: {}", failed.join("; "));
}

fn panel_count(script: &MangaScript) -> usize { script.scenes.iter().map(|scene| scene.panels.len()).sum() }

#[test]
fn table_cut_pipeline_writes_inspectable_artifacts() {
    let out_dir = TempDir::new("table");
    let options = options(out_dir.path(), false, true, true);

    let output = run_manga_stages(&options).unwrap();
    assert_qa_passed(&output);
    assert_eq!(output.canon.cut, CutMode::Table);

    for beat in &output.canon.beats {
        assert_eq!(beat.visibility, VisibilityChannel::Public);
        for fact in &beat.facts {
            assert_ne!(fact.channel, Some(VisibilityChannel::PrivateCommentary));
            assert_ne!(fact.class, FactClass::Reported);
            assert!(!fact.evidence.iter().any(|entry| entry.starts_with("private_thought:")));
        }
    }

    write_stage_artifacts(&options, &output).unwrap();

    for file_name in [
        "canon.json",
        "canon.md",
        "treatment.json",
        "treatment.md",
        "script.json",
        "script.md",
        "storyboard.json",
        "art-bible.json",
        "prompts.json",
        "qa-report.json",
        "run.json",
    ] {
        assert!(out_dir.path().join(file_name).is_file(), "missing {file_name}");
    }

    let canon: CanonLedger = read_json(out_dir.path(), "canon.json");
    assert_eq!(canon, output.canon);
    assert_eq!(canon.cut, CutMode::Table);
    assert_eq!(
        read_json::<StoryTreatment>(out_dir.path(), "treatment.json"),
        output.treatment
    );
    let script: MangaScript = read_json(out_dir.path(), "script.json");
    assert_eq!(script, output.script);
    let storyboard: Storyboard = read_json(out_dir.path(), "storyboard.json");
    assert_eq!(storyboard, output.storyboard.clone().unwrap());
    assert!(!storyboard.pages.is_empty());
    let art_bible: ArtBible = read_json(out_dir.path(), "art-bible.json");
    assert_eq!(art_bible, output.art_bible.clone().unwrap());
    let prompts: PanelPrompts = read_json(out_dir.path(), "prompts.json");
    assert_eq!(prompts, output.prompts.clone().unwrap());
    assert_eq!(prompts.panels.len(), panel_count(&script));

    let qa_report: QaReport = read_json(out_dir.path(), "qa-report.json");
    assert_eq!(qa_report, output.qa);
    assert!(qa_report.passed);
    assert!(qa_report.checks.iter().any(|check| check.id == "storyboard.pages_nonempty"));
    assert!(qa_report.checks.iter().any(|check| check.id == "prompts.panel_coverage"));

    let run: Value = read_json(out_dir.path(), "run.json");
    assert_eq!(run["game_id"], canon.game_id);
    assert_eq!(run["cut"], "table");
    assert_eq!(run["page_budget"], 16);
    assert_eq!(run["flags"]["directors_cut"], false);
    assert_eq!(run["flags"]["include_storyboard"], true);
    assert_eq!(run["flags"]["include_art"], true);
    assert_eq!(run["flags"]["render_preview"], true);
    assert_eq!(run["flags"]["generate_art"], false);
    assert_eq!(run["flags"]["image_provider"], "google");
    assert_eq!(run["flags"]["image_model"], "gemini-3.1-flash-image");
    assert_eq!(run["flags"]["force_art"], false);
    assert_eq!(run["counts"]["beats"], canon.beats.len());
    assert_eq!(run["counts"]["panels"], panel_count(&script));
    assert_eq!(run["counts"]["pages"], storyboard.pages.len());
    assert_eq!(run["qa_passed"], true);

    let canon_md = fs::read_to_string(out_dir.path().join("canon.md")).unwrap();
    assert!(canon_md.contains("Blasphemous Act"));
    let treatment_md = fs::read_to_string(out_dir.path().join("treatment.md")).unwrap();
    assert!(treatment_md.contains("Story treatment"));
    let script_md = fs::read_to_string(out_dir.path().join("script.md")).unwrap();
    assert!(script_md.contains("Manga script"));
}

#[test]
fn default_pipeline_stops_after_script_and_skips_optional_files() {
    let out_dir = TempDir::new("default");
    let options = options(out_dir.path(), false, false, false);

    let output = run_manga_stages(&options).unwrap();
    assert_qa_passed(&output);
    assert!(output.storyboard.is_none());
    assert!(output.art_bible.is_none());
    assert!(output.prompts.is_none());

    write_stage_artifacts(&options, &output).unwrap();

    for file_name in [
        "canon.json",
        "canon.md",
        "treatment.json",
        "treatment.md",
        "script.json",
        "script.md",
        "qa-report.json",
        "run.json",
    ] {
        assert!(out_dir.path().join(file_name).is_file(), "missing {file_name}");
    }
    for file_name in ["storyboard.json", "art-bible.json", "prompts.json"] {
        assert!(!out_dir.path().join(file_name).exists(), "{file_name} should not be written");
    }

    let run: Value = read_json(out_dir.path(), "run.json");
    assert_eq!(run["counts"]["pages"], Value::Null);
    assert_eq!(run["flags"]["include_storyboard"], false);
    assert_eq!(run["flags"]["include_art"], false);
    assert_eq!(run["flags"]["render_preview"], false);
    assert_eq!(run["qa_passed"], true);
}

#[test]
fn art_flag_builds_storyboard_when_storyboard_flag_is_off() {
    let out_dir = TempDir::new("art-only");
    let options = options(out_dir.path(), false, false, true);

    let output = run_manga_stages(&options).unwrap();
    assert_qa_passed(&output);
    assert!(output.storyboard.is_some());
    assert!(output.art_bible.is_some());
    assert!(output.prompts.is_some());
}

#[test]
fn directors_cut_pipeline_carries_private_commentary() {
    let out_dir = TempDir::new("directors");
    let options = options(out_dir.path(), true, true, true);

    let output = run_manga_stages(&options).unwrap();
    assert_qa_passed(&output);
    assert_eq!(output.canon.cut, CutMode::DirectorsCut);

    let private_facts = output
        .canon
        .beats
        .iter()
        .flat_map(|beat| beat.facts.iter())
        .filter(|fact| fact.class == FactClass::Reported && fact.channel == Some(VisibilityChannel::PrivateCommentary))
        .collect::<Vec<_>>();
    assert!(!private_facts.is_empty());
    assert!(
        private_facts
            .iter()
            .any(|fact| fact.evidence.iter().any(|entry| entry.starts_with("private_thought:")))
    );

    write_stage_artifacts(&options, &output).unwrap();
    let canon: CanonLedger = read_json(out_dir.path(), "canon.json");
    assert_eq!(canon.cut, CutMode::DirectorsCut);
    let run: Value = read_json(out_dir.path(), "run.json");
    assert_eq!(run["cut"], "directors_cut");
    assert_eq!(run["flags"]["directors_cut"], true);
}
