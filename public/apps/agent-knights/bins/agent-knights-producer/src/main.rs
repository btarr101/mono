//! Thin composition root for the standalone Agent Knights producer CLI.

use std::path::PathBuf;

use agent_knights_artifacts::CutMode;
use agent_knights_producer::pipeline::{MangaStageOptions, MangaStageOutput, run_manga_stages, write_stage_artifacts};
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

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
    /// Render the SVG/HTML comic preview (implies --storyboard and --art).
    #[arg(long)]
    preview: bool,
    /// Run every stage and render the preview (implies --storyboard, --art, --preview).
    #[arg(long)]
    all: bool,
    /// Local Scryfall card catalog for actual Magic card art references.
    #[arg(long, default_value = "data/cards.json")]
    cards: PathBuf,
    /// Skip Scryfall online queries for in-universe printings (offline/local only).
    #[arg(long)]
    offline_card_refs: bool,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Manga(args) => run_manga(args),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MangaModes {
    include_storyboard: bool,
    include_art: bool,
    render_preview: bool,
}

fn resolve_modes(storyboard: bool, art: bool, preview: bool, all: bool) -> MangaModes {
    let render_preview = all || preview;
    let include_art = render_preview || art;
    let include_storyboard = include_art || storyboard;
    MangaModes {
        include_storyboard,
        include_art,
        render_preview,
    }
}

fn run_manga(args: MangaArgs) -> Result<()> {
    let modes = resolve_modes(args.storyboard, args.art, args.preview, args.all);

    let options = MangaStageOptions {
        archive_dir: args.archive,
        out_dir: args.out,
        directors_cut: args.directors_cut,
        page_budget: args.page_budget,
        include_storyboard: modes.include_storyboard,
        include_art: modes.include_art,
        render_preview: modes.render_preview,
        cards_json: Some(args.cards),
        fetch_in_universe_card_refs: !args.offline_card_refs,
    };

    let output = run_manga_stages(&options)?;
    let written_files = write_stage_artifacts(&options, &output)?;

    print_summary(&options, &output, &written_files);

    if modes.render_preview {
        let storyboard = output.storyboard.as_ref().context("preview requires a storyboard")?;
        let prompts = output.prompts.as_ref().context("preview requires panel prompts")?;
        let preview_dir = options.out_dir.join("preview");
        let art_bible = output.art_bible.as_ref().context("preview requires an art bible")?;
        let rendered = agent_knights_renderer::render_preview(storyboard, &output.script, prompts, art_bible, &preview_dir)?;
        println!("Preview: {} page(s) in {}", rendered.page_paths.len(), preview_dir.display());
        for path in &rendered.page_paths {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_mode_implications_are_resolved() {
        assert_eq!(
            resolve_modes(false, false, false, false),
            MangaModes {
                include_storyboard: false,
                include_art: false,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(true, false, false, false),
            MangaModes {
                include_storyboard: true,
                include_art: false,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(false, true, false, false),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                render_preview: false,
            }
        );
        assert_eq!(
            resolve_modes(false, false, true, false),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                render_preview: true,
            }
        );
        assert_eq!(
            resolve_modes(false, false, false, true),
            MangaModes {
                include_storyboard: true,
                include_art: true,
                render_preview: true,
            }
        );
    }
}
