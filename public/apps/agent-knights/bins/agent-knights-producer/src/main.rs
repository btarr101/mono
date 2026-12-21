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
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Manga(args) => run_manga(args),
    }
}

fn run_manga(args: MangaArgs) -> Result<()> {
    let include_art = args.all || args.preview || args.art;
    let include_storyboard = include_art || args.storyboard;
    let render_preview = args.all || args.preview;

    let options = MangaStageOptions {
        archive_dir: args.archive,
        out_dir: args.out,
        directors_cut: args.directors_cut,
        page_budget: args.page_budget,
        include_storyboard,
        include_art,
    };

    let output = run_manga_stages(&options)?;
    write_stage_artifacts(&options, &output)?;

    print_summary(&options, &output);

    if render_preview {
        let storyboard = output.storyboard.as_ref().context("preview requires a storyboard")?;
        let prompts = output.prompts.as_ref().context("preview requires panel prompts")?;
        let preview_dir = options.out_dir.join("preview");
        let rendered = agent_knights_renderer::render_preview(storyboard, &output.script, prompts, &preview_dir)?;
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

fn print_summary(options: &MangaStageOptions, output: &MangaStageOutput) {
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
    for file_name in artifact_files(output) {
        println!("  {file_name}");
    }
}

fn artifact_files(output: &MangaStageOutput) -> Vec<&'static str> {
    let mut files = vec![
        "canon.json",
        "canon.md",
        "treatment.json",
        "treatment.md",
        "script.json",
        "script.md",
    ];
    if output.storyboard.is_some() {
        files.push("storyboard.json");
    }
    if output.art_bible.is_some() {
        files.push("art-bible.json");
    }
    if output.prompts.is_some() {
        files.push("prompts.json");
    }
    files.push("qa-report.json");
    files.push("run.json");
    files
}
