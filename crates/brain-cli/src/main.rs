//! Command line tool `brain` over the workspace crates (contracts/cli.md).

mod args;
mod blobs;
mod config;
mod device;
mod error;
mod history;
mod host;
mod intake;
mod output;
mod render;
mod sources;
#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;
mod wiki;

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

use crate::args::{Cli, Command, HistoryCommand, IntakeCommand, SourcesCommand, WikiCommand};
use crate::error::CliResult;
use crate::host::Host;
use crate::output::{render_error, Report};

fn run(cli: Cli) -> CliResult<Report> {
    let mut host = Host::open(&cli.global)?;
    match cli.command {
        Command::Wiki(WikiCommand::AddPage {
            expert,
            title,
            kind,
        }) => wiki::add_page(&mut host, &expert, &title, kind),
        Command::Wiki(WikiCommand::Show { id }) => wiki::show(&host, &id),
        Command::Wiki(WikiCommand::Search { query, expert }) => {
            wiki::search_claims(&host, &query, expert.as_deref())
        }
        Command::Ask { question, expert } => {
            wiki::ask_wiki(&mut host, &question, expert.as_deref())
        }
        Command::Intake(IntakeCommand::Propose { file }) => intake::propose_file(&mut host, &file),
        Command::Sources(SourcesCommand::Add {
            locator,
            keep_full_copy,
        }) => sources::add(&mut host, &locator, keep_full_copy),
        Command::Sources(SourcesCommand::KeepFullCopy { source_id }) => {
            sources::keep_full_copy(&mut host, &source_id)
        }
        Command::Sources(SourcesCommand::Verify { quote_id }) => {
            sources::verify(&mut host, &quote_id)
        }
        Command::Sources(SourcesCommand::Rate {
            source_id,
            level,
            reason,
        }) => sources::rate(&host, &source_id, level, &reason),
        Command::History(HistoryCommand::Remove { id, reason, yes }) => history::remove(
            &mut host,
            &id,
            &reason,
            yes,
            &mut std::io::stderr(),
            &mut std::io::stdin().lock(),
        ),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let as_json = cli.global.json;
    match run(cli) {
        Ok(report) => {
            let _ = writeln!(std::io::stdout(), "{}", report.render(as_json));
            ExitCode::from(report.code)
        }
        Err(error) => {
            let rendered = render_error(&error, as_json);
            if as_json {
                let _ = writeln!(std::io::stdout(), "{rendered}");
            } else {
                let _ = writeln!(std::io::stderr(), "{rendered}");
            }
            ExitCode::from(error.code)
        }
    }
}
