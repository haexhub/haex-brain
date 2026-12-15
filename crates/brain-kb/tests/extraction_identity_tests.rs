//! Quotes keep the identity of the extraction they were verified in (T063i, FR-053): two files
//! of one repository commit are one source version with two extractions, and every quote is
//! checked against, identified by and recorded with its own file.

mod common;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, Measure, StructuredValue, Value as ClaimValue};
use brain_core::ids::{QuoteId, RepositoryPath};
use brain_core::intake::{Content, Stage};
use brain_core::ports::{FetchMetadata, Fetched};
use brain_kb::propose::{propose, ProposalInput, QuoteInput};
use brain_kb::read::where_from;
use brain_kb::sources::{RepositoryFile, SourceRequest};
use brain_kb::view::QuoteOrigin;
use brain_store::source_repo::SourceType;
use common::*;
use serde_json::Value;

const REPOSITORY: &str = "https://example.org/physik.git";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER_FILE_QUOTE: &str =
    "Ein mathematisches Pendel mit der Masse m = 0,50 kg schwingt langsam.";

fn path(name: &str) -> RepositoryPath {
    RepositoryPath::parse(name).unwrap()
}

/// Serves `text` as the file `name` of the repository at `COMMIT`.
fn serve_file(world: &World, name: &str, text: &str) {
    world.permit.allow(REPOSITORY);
    world.fetch.respond_file(
        REPOSITORY,
        COMMIT,
        &path(name),
        Fetched {
            bytes: text.as_bytes().to_vec(),
            metadata: FetchMetadata {
                retrieved_from: REPOSITORY.to_owned(),
                content_type: None,
                revision: Some(COMMIT.to_owned()),
            },
        },
    );
}

fn file_quote(name: &str, text: &str) -> QuoteInput {
    QuoteInput {
        source: SourceRequest {
            locator: REPOSITORY.to_owned(),
            ty: SourceType::Repository,
            file: Some(RepositoryFile {
                revision: COMMIT.to_owned(),
                path: path(name),
            }),
        },
        text: text.to_owned(),
        language: "de".to_owned(),
    }
}

/// The pendulum claim quoting each `(file, quote)`.
fn quoting(page: brain_core::ids::PageId, quotes: &[(&str, &str)]) -> ProposalInput {
    let mut input = pendulum(page);
    input.quotes = quotes
        .iter()
        .map(|(name, text)| file_quote(name, text))
        .collect();
    input
}

#[test]
fn quotes_from_two_files_of_one_commit_are_each_checked_against_their_own_file() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    serve_file(&world, "a.txt", SOURCE_TEXT);
    serve_file(&world, "b.txt", OTHER_FILE_QUOTE);
    let input = quoting(page, &[("a.txt", QUOTE), ("b.txt", OTHER_FILE_QUOTE)]);
    let outcome = propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    assert_eq!(outcome.stage, Stage::Integrated, "{:?}", outcome.rejection);
    assert_eq!(outcome.quotes.len(), 2);
    let view = where_from(&conn, &world.env(), &Actor::User, new_claim(&outcome)).unwrap();
    let mut by_file: Vec<(String, String)> = view
        .origins()
        .map(|origin| {
            let file = origin.extraction.path.as_ref().unwrap().as_str().to_owned();
            (file, origin.quote.text.clone())
        })
        .collect();
    by_file.sort();
    assert_eq!(
        by_file,
        [
            ("a.txt".to_owned(), QUOTE.to_owned()),
            ("b.txt".to_owned(), OTHER_FILE_QUOTE.to_owned())
        ]
    );
}

#[test]
fn equal_spans_in_two_extractions_give_two_quote_ids_derived_from_each_extraction() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    serve_file(&world, "a.txt", SOURCE_TEXT);
    serve_file(&world, "b.txt", SOURCE_TEXT);
    let input = quoting(page, &[("a.txt", QUOTE), ("b.txt", QUOTE)]);
    let outcome = propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    assert_eq!(outcome.stage, Stage::Integrated, "{:?}", outcome.rejection);
    let view = where_from(&conn, &world.env(), &Actor::User, new_claim(&outcome)).unwrap();
    let origins: Vec<&QuoteOrigin> = view.origins().collect();
    assert_eq!(origins.len(), 2);
    assert_eq!(
        origins[0].quote.normalized_span,
        origins[1].quote.normalized_span
    );
    assert_eq!(origins[0].version.id, origins[1].version.id, "one commit");
    assert_ne!(origins[0].extraction.id, origins[1].extraction.id);
    assert_ne!(origins[0].quote.id, origins[1].quote.id);
    for origin in origins {
        assert_eq!(
            origin.quote.id,
            QuoteId::derive_in_extraction(&origin.extraction.id, &origin.quote.normalized_span)
        );
    }
}

#[test]
fn the_replay_record_keeps_the_extraction_of_every_quote_of_one_version() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    serve_file(&world, "a.txt", SOURCE_TEXT);
    serve_file(&world, "b.txt", OTHER_FILE_QUOTE);
    let input = quoting(page, &[("a.txt", QUOTE), ("b.txt", OTHER_FILE_QUOTE)]);
    let outcome = propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    let view = where_from(&conn, &world.env(), &Actor::User, new_claim(&outcome)).unwrap();
    let extraction_of = |text: &str| {
        view.origins()
            .find(|origin| origin.quote.text == text)
            .map(|origin| origin.extraction.id.to_string())
            .unwrap()
    };
    let (draft, results): (String, String) = conn
        .query_row(
            "SELECT claim_draft, check_results FROM proposal",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let draft: Value = serde_json::from_str(&draft).unwrap();
    let results: Value = serde_json::from_str(&results).unwrap();
    for (index, text) in [QUOTE, OTHER_FILE_QUOTE].into_iter().enumerate() {
        assert_eq!(draft["quotes"][index]["text"], text);
        assert_eq!(
            draft["quotes"][index]["source_extraction"],
            extraction_of(text).as_str()
        );
        assert_eq!(
            results["quotes"][index]["extraction_id"],
            extraction_of(text).as_str()
        );
    }
}

#[test]
fn a_new_claim_from_one_file_rechecks_only_the_quotes_of_that_file() {
    let (mut conn, world) = (db(), World::new());
    let page = seed(&mut conn);
    serve_file(&world, "a.txt", SOURCE_TEXT);
    serve_file(&world, "b.txt", OTHER_FILE_QUOTE);
    let input = quoting(page, &[("a.txt", QUOTE), ("b.txt", OTHER_FILE_QUOTE)]);
    propose(&mut conn, &world.env(), &Actor::User, input).unwrap();
    let mut again = quoting(page, &[("a.txt", QUOTE)]);
    again.content = Content::Structured(StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Surface("Länge".into())),
        ClaimValue::Measure(Measure {
            value: 1.0,
            unit: "m".into(),
            uncertainty: None,
        }),
    ));
    let outcome = propose(&mut conn, &world.env(), &Actor::User, again).unwrap();
    assert_eq!(outcome.stage, Stage::Integrated, "{:?}", outcome.rejection);
    let checked: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT q.path FROM quote_check c JOIN quote q ON q.id = c.quote_id")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(checked, ["a.txt"]);
}
