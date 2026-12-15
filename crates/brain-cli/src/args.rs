//! The command line of `brain` (contracts/cli.md). Every command accepts `--data`, `--config`
//! and `--json`; no path is built in.

use std::path::PathBuf;

use brain_core::credibility::Level;
use brain_store::wiki_repo::PageKind;
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "brain",
    version,
    about = "Knowledge-grounded experts on the command line"
)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Args)]
pub struct Global {
    /// Directory for the database and the `brain/` full copies; overrides `data_dir` of the
    /// config.
    #[arg(long, global = true, value_name = "DIR")]
    pub data: Option<PathBuf>,
    /// Config file with the permitted sources and the other settings.
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Print JSON instead of plain text.
    #[arg(long, global = true)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Pages and claims with their provenance.
    #[command(subcommand)]
    Wiki(WikiCommand),
    /// Offer claims for intake.
    #[command(subcommand)]
    Intake(IntakeCommand),
    /// Sources and their fingerprints.
    #[command(subcommand)]
    Sources(SourcesCommand),
    /// Answer from the wiki, without a model.
    Ask {
        question: String,
        /// Only claims of this expert's wiki.
        #[arg(long)]
        expert: Option<String>,
    },
    /// The history of the wiki.
    #[command(subcommand)]
    History(HistoryCommand),
}

#[derive(Debug, Subcommand)]
pub enum WikiCommand {
    /// Add a page to an expert's wiki; a new expert is created with its wiki.
    AddPage {
        #[arg(long)]
        expert: String,
        #[arg(long)]
        title: String,
        /// concept, frame, definition or overview.
        #[arg(long, default_value = "concept", value_parser = page_kind)]
        kind: PageKind,
    },
    /// Show a claim with its provenance, or a page with its claims.
    Show { id: String },
    /// Search claims without a model.
    Search {
        query: String,
        #[arg(long)]
        expert: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum IntakeCommand {
    /// Offer the claim described in a TOML file; prints the stage and the check results.
    Propose { file: PathBuf },
}

#[derive(Debug, Subcommand)]
pub enum SourcesCommand {
    /// Fetch a permitted source and record its fingerprint.
    Add {
        locator: String,
        /// Also keep a full copy of the source under `brain/` (FR-096).
        #[arg(long)]
        keep_full_copy: bool,
    },
    /// Keep a full copy of a stored source: fetches it again and reports the version the copy
    /// belongs to, or why none could be made.
    KeepFullCopy { source_id: String },
    /// Fetch the quote's source again, check the quote and show its re-check state.
    Verify { quote_id: String },
    /// Record your credibility rating of a source; it is added to the rating history and
    /// replaces no earlier rating.
    Rate {
        source_id: String,
        /// unrated, low, medium or high.
        #[arg(long, value_parser = level)]
        level: Level,
        /// Why the source deserves this level.
        #[arg(long)]
        reason: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum HistoryCommand {
    /// Remove a source version or an earlier claim revision permanently (FR-061).
    Remove {
        id: String,
        #[arg(long)]
        reason: String,
        /// Confirm without the question on the terminal.
        #[arg(long)]
        yes: bool,
    },
}

fn page_kind(text: &str) -> Result<PageKind, String> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| format!("unknown page kind {text:?}"))
}

fn level(text: &str) -> Result<Level, String> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| format!("unknown level {text:?}"))
}
