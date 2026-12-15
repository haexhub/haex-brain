use brain_core::claim::ClaimType;
use brain_core::intake::Content;
use brain_store::source_repo::SourceType;

use super::*;
use crate::error::USAGE;

const STRUCTURED: &str = r#"
expert = "Physik"
page = "Pendel"
type = "measured_value"
frame_independent = true

[structured]
subject = { kind = "surface", value = "Pendel" }
property = { kind = "term", value = "mass" }
value = { kind = "measure", value = { value = 0.5, unit = "kg" } }

[[quotes]]
source = "pendel.txt"
text = "Masse m = 0,50 kg"
language = "de"
"#;

fn parse(text: &str) -> ProposalFile {
    toml::from_str(text).unwrap()
}

fn quote_entry(source: &str) -> QuoteEntry {
    QuoteEntry {
        source: source.into(),
        text: "Text".into(),
        language: "de".into(),
        revision: None,
        path: None,
    }
}

#[test]
fn a_structured_proposal_file_is_read() {
    let file = parse(STRUCTURED);
    assert_eq!(file.ty, ClaimType::MeasuredValue);
    assert!(file.frame_independent);
    assert!(matches!(content(&file).unwrap(), Content::Structured(_)));
    let quote = quote(&file.quotes[0]).unwrap();
    assert_eq!(quote.source.ty, SourceType::TextFile);
    assert_eq!(quote.language, "de");
}

#[test]
fn a_proposal_needs_exactly_one_kind_of_content() {
    let both = format!("free_text = \"Ein Pendel.\"\n{STRUCTURED}");
    assert_eq!(content(&parse(&both)).unwrap_err().code, USAGE);
    let none = STRUCTURED.split("[structured]").next().unwrap().to_owned();
    assert_eq!(content(&parse(&none)).unwrap_err().code, USAGE);
}

#[test]
fn an_unknown_key_in_the_file_is_refused() {
    let typo = STRUCTURED.replace("frame_independent", "frame_independant");
    assert!(toml::from_str::<ProposalFile>(&typo).is_err());
}

#[test]
fn the_source_type_follows_the_locator() {
    assert_eq!(request("https://example.org/a", None).ty, SourceType::Web);
    assert_eq!(request("HTTP://example.org/a", None).ty, SourceType::Web);
    assert_eq!(
        request("https://example.org/report.pdf", None).ty,
        SourceType::Pdf
    );
    assert_eq!(request("papers/Paper.PDF", None).ty, SourceType::Pdf);
    assert_eq!(request("notes/a.txt", None).ty, SourceType::TextFile);
}

#[test]
fn a_repository_quote_needs_revision_and_path() {
    let mut entry = quote_entry("https://example.org/repo.git");
    entry.revision = Some("0123456789abcdef0123456789abcdef01234567".into());
    assert_eq!(quote(&entry).unwrap_err().code, USAGE);
    entry.path = Some("src/lib.rs".into());
    let quote = quote(&entry).unwrap();
    assert_eq!(quote.source.ty, SourceType::Repository);
    assert_eq!(quote.source.file.unwrap().path.as_str(), "src/lib.rs");
}
