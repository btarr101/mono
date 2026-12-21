//! Thin composition root for the standalone Agent Knights producer CLI.

use std::path::{Path, PathBuf};

use agent_knights_artifacts::CutMode;
use agent_knights_producer::{
    artgen::{ART_REFERENCES_FILE, ModelArtOutput, PANEL_IMAGES_FILE},
    google_image::{self, DEFAULT_GOOGLE_IMAGE_MODEL},
    pipeline::{
        MangaStageOptions, MangaStageOutput, ModelArtStageOptions, generate_model_art_stage, run_manga_stages,
        write_stage_artifacts,
    },
};
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(version, about = "Agent Knights standalone producer CLI")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the POC manga pipeline over a recorded game archive.
    Manga(MangaArgs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ImageProviderArg {
    Google,
    Mock,
}

impl ImageProviderArg {
    fn as_str(self) -> &'static str {
        match self {
            ImageProviderArg::Google => "google",
            ImageProviderArg::Mock => "mock",
        }
    }
}

#[derive(Debug, Args)]
struct MangaArgs {
    /// Recorded game archive directory.
    #[arg(long)]
    archive: PathBuf,
    /// Directory to write generated artifacts into.
    #[arg(long)]
    out: PathBuf,
    /// Use Director's Cut (include private thoughts and hidden draws).
    #[arg(long)]
    directors_cut: bool,
    /// Target page budget for the treatment.
    #[arg(long, default_value_t = 16)]
    page_budget: u32,
    /// Build the storyboard page plan.
    #[arg(long)]
    storyboard: bool,
    /// Build the art bible and panel prompts (implies --storyboard).
    #[arg(long)]
    art: bool,
    /// Generate reference sheets and panel plates with the image provider (implies --storyboard and --art).
    #[arg(long)]
    generate_art: bool,
    /// Render the composed SVG/HTML preview (implies --storyboard, --art, and image generation for the google provider).
    #[arg(long)]
    preview: bool,
    /// Run every stage, generate art, and render the preview (implies --storyboard, --art, --generate-art, --preview).
    #[arg(long)]
    all: bool,
    /// Image generation provider (`mock` uses the deterministic vector fallback and no API calls).
    #[arg(long, value_enum, default_value_t = ImageProviderArg::Google)]
    image_provider: ImageProviderArg,
    /// Image model for the Google provider.
    #[arg(long, default_value = DEFAULT_GOOGLE_IMAGE_MODEL)]
    image_model: String,
    /// Regenerate reference sheets and panels even when cached images match prompt hashes.
    #[arg(long)]
    force_art: bool,
    /// Path to a .env file containing GOOGLE_GEMINI_API_KEY (default: search current directory ancestors).
    #[arg(long)]
    env_file: Option<PathBuf>,
    /// Local Scryfall card catalog for actual Magic card art references
    /// (default: data/cards.json from cwd, then the app root).
    #[arg(long)]
    cards: Option<PathBuf>,
    /// Skip Scryfall online queries for in-universe printings (offline/local only).
    #[arg(long)]
    offline_card_refs: bool,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Manga(args) => run_manga(args),
    }
}

fn default_cards_path() -> PathBuf {
    let relative = PathBuf::from("data/cards.json");
    if relative.is_file() {
        return relative;
    }
    let app_relative = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/cards.json");
    if app_relative.is_file() {
        return app_relative;
    }
    relative
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MangaModes {
    include_storyboard: bool,
    include_art: bool,
    generate_art: bool,
    render_preview: bool,
}

fn resolve_modes(
    storyboard: bool,
    art: bool,
    generate_art: bool,
    preview: bool,
    all: bool,
    image_provider: ImageProviderArg,
) -> MangaModes {
    let render_preview = all || preview;
    let generate_art = match image_provider {
        ImageProviderArg::Google => all || generate_art || preview,
        ImageProviderArg::Mock => false,
    };
    let include_art = render_preview || generate_art || art;
    let include_storyboard = include_art || storyboard;
    MangaModes {
        include_storyboard,
        include_art,
        generate_art,
        render_preview,
    }
}

fn run_manga(args: MangaArgs) -> Result<()> {
    if args.generate_art && args.image_provider == ImageProviderArg::Mock {
        bail!("--generate-art needs an image provider that generates images; use --image-provider google");
    }

    let modes = resolve_modes(
        args.storyboard,
        args.art,
        args.generate_art,
        args.preview,
        args.all,
        args.image_provider,
    );

    let options = MangaStageOptions {
        archive_dir: args.archive,
        out_dir: args.out,
        directors_cut: args.directors_cut,
        page_budget: args.page_budget,
        include_storyboard: modes.include_storyboard,
        include_art: modes.include_art,
        render_preview: modes.render_preview,
        cards_json: Some(args.cards.unwrap_or_else(default_cards_path)),
        fetch_in_universe_card_refs: !args.offline_card_refs,
        generate_art: modes.generate_art,
        image_provider: args.image_provider.as_str().to_owned(),
        image_model: args.image_model.clone(),
        force_art: args.force_art,
    };

    let output = run_manga_stages(&options)?;
    let written_files = write_stage_artifacts(&options, &output)?;

    print_summary(&options, &output, &written_files);

    let model_art = if modes.generate_art {
        let api_key = google_image::resolve_google_api_key(args.env_file.as_deref())?;
        let stage_options = ModelArtStageOptions {
            out_dir: options.out_dir.clone(),
            force: args.force_art,
        };
        let generated = generate_model_art_stage(&output, &api_key, &args.image_model, &stage_options)?;
        for warning in &generated.warnings {
            eprintln!("warning: {warning}");
        }
        print_art_summary(&generated, &options.out_dir);
        Some(generated)
    } else {
        None
    };

    if modes.render_preview {
        let storyboard = output.storyboard.as_ref().context("preview requires a storyboard")?;
        let prompts = output.prompts.as_ref().context("preview requires panel prompts")?;
        let preview_dir = options.out_dir.join("preview");
        let art_bible = output.art_bible.as_ref().context("preview requires an art bible")?;
        let rendered = match args.image_provider {
            ImageProviderArg::Google => {
                let generated = model_art.as_ref().context("Google preview requires generated panel images")?;
                agent_knights_renderer::render_preview_with_plates(
                    storyboard,
                    &output.script,
                    prompts,
                    art_bible,
                    &generated.panel_images,
                    &options.out_dir,
                    &preview_dir,
                )?
            }
            ImageProviderArg::Mock => {
                agent_knights_renderer::render_preview(storyboard, &output.script, prompts, art_bible, &preview_dir)?
            }
        };
        println!("Preview: {} page(s) in {}", rendered.page_paths.len(), preview_dir.display());
        for path in &rendered.page_paths {
            println!("  {}", preview_dir.join(path).display());
        }
        let final_pages = agent_knights_renderer::render_high_res_pages(
            &rendered.page_paths,
            &preview_dir,
            agent_knights_renderer::HIGH_RES_PAGE_WIDTH,
            agent_knights_renderer::HIGH_RES_PAGE_HEIGHT,
        )?;
        println!("Final high-res images: {}", preview_dir.join("final").display());
        for path in &final_pages {
            println!("  {}", preview_dir.join(path).display());
        }
    }

    if !output.qa.passed {
        let failed = output.qa.checks.iter().filter(|check| !check.passed).collect::<Vec<_>>();
        eprintln!("QA failed with {} failed check(s):", failed.len());
        for check in &failed {
            eprintln!("  - {}: {}", check.id, check.message);
        }
        bail!("QA failed; artifacts were written to {}", options.out_dir.display());
    }

    Ok(())
}

fn print_summary(options: &MangaStageOptions, output: &MangaStageOutput, written_files: &[String]) {
    let cut = match output.canon.cut {
        CutMode::Table => "table",
        CutMode::DirectorsCut => "directors_cut",
    };
    let panels: usize = output.script.scenes.iter().map(|scene| scene.panels.len()).sum();
    println!("Game: {}", output.canon.game_id);
    println!("Cut: {cut}");
    println!("Beats: {}", output.canon.beats.len());
    println!("Panels: {panels}");
    if let Some(storyboard) = &output.storyboard {
        println!("Pages: {}", storyboard.pages.len());
    }
    if let Some(prompts) = &output.prompts {
        println!("Prompts: {}", prompts.panels.len());
    }
    println!("QA: {}", if output.qa.passed { "passed" } else { "FAILED" });
    println!("Artifacts: {}", options.out_dir.display());
    for file_name in written_files {
        println!("  {file_name}");
    }
}

fn print_art_summary(generated: &ModelArtOutput, out_dir: &Path) {
    let stats = &generated.stats;
    println!(
        "Image backend: {} ({} reference image(s) generated, {} reused; {} panel(s) generated, {} reused)",
        generated.panel_images.backend,
        stats.generated_references,
        stats.reused_references,
        stats.generated_panels,
        stats.reused_panels,
    );
    println!("Art artifacts: {}", out_dir.display());
    for file in [ART_REFERENCES_FILE, PANEL_IMAGES_FILE] {
        println!("  {file}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_mode_implications_are_resolved() {
        let google = ImageProviderArg::Google;
        let mock = ImageProviderArg::Mock;

        assert_eq!(
            resolve_modes(false, false, false, false, false, google),
            MangaModes {
                include_storyboard: false,
                include_art: false,
                generate_art: false,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(true, false, false, false, false, google),
            MangaModes {
                include_storyboard: true,
                include_art: false,
                generate_art: false,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(false, true, false, false, false, google),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: false,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(false, false, true, false, false, google),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: true,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(false, false, false, true, false, google),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: true,
                render_preview: true,
            }
        );
        assert_eq!(
            resolve_modes(false, false, false, false, true, google),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: true,
                render_preview: true,
            }
        );
        assert_eq!(
            resolve_modes(false, false, false, true, false, mock),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: false,
                render_preview: true,
            }
        );
        assert_eq!(
            resolve_modes(false, false, false, false, true, mock),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                generate_art: false,
                render_preview: true,
            }
        );
    }
}
