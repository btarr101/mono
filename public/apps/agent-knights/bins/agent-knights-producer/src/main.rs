//! Thin composition root for the standalone Agent Knights producer CLI.

use std::path::PathBuf;

use agent_knights_artifacts::CutMode;
use agent_knights_producer::pipeline::{MangaStageOptions, MangaStageOutput, run_manga_stages, write_stage_artifacts};
use anyhow::{Result, bail};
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
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Manga(args) => run_manga(args),
    }
}

fn run_manga(args: MangaArgs) -> Result<()> {
    let options = MangaStageOptions {
        archive_dir: args.archive,
        out_dir: args.out,
        directors_cut: args.directors_cut,
        page_budget: args.page_budget,
        include_storyboard: args.storyboard,
    };

    let output = run_manga_stages(&options)?;
    let written_files = write_stage_artifacts(&options, &output)?;

    print_summary(&options, &output, &written_files);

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
    println!("QA: {}", if output.qa.passed { "passed" } else { "FAILED" });
    println!("Artifacts: {}", options.out_dir.display());
    for file_name in written_files {
        println!("  {file_name}");
    }
}
