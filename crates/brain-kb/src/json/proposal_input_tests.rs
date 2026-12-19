use brain_core::claim::ClaimType;
use brain_core::intake::Content;
use brain_store::source_repo::SourceType;
use serde_json::json;

use super::*;

fn structured() -> Value {
    json!({
        "expert": "Physik",
        "page": "Pendel",
        "type": "measured_value",
        "frame_independent": true,
        "structured": {
            "subject": { "kind": "surface", "value": "Pendel" },
            "property": { "kind": "term", "value": "mass" },
            "value": { "kind": "measure", "value": { "value": 0.5, "unit": "kg" } }
        },
        "quotes": [{ "source": "pendel.txt", "text": "Masse m = 0,50 kg", "language": "de" }]
    })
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

fn is_invalid<T: std::fmt::Debug>(result: KbResult<T>) -> bool {
    matches!(result, Err(KbError::Invalid(_)))
}

#[test]
fn a_structured_proposal_is_read() {
    let proposal = parse(&structured()).unwrap();
    assert_eq!(proposal.ty, ClaimType::MeasuredValue);
    assert!(proposal.frame_independent);
    assert!(matches!(
        content(&proposal).unwrap(),
        Content::Structured(_)
    ));
    let quote = quote(&proposal.quotes[0]).unwrap();
    assert_eq!(quote.source.ty, SourceType::TextFile);
    assert_eq!(quote.language, "de");
}

#[test]
fn a_proposal_needs_exactly_one_kind_of_content() {
    let mut both = structured();
    both["free_text"] = json!("Ein Pendel.");
    assert!(is_invalid(content(&parse(&both).unwrap())));
    let mut none = structured();
    none.as_object_mut().unwrap().remove("structured");
    assert!(is_invalid(content(&parse(&none).unwrap())));
}

#[test]
fn an_unknown_key_is_refused() {
    let mut typo = structured();
    let object = typo.as_object_mut().unwrap();
    let flag = object.remove("frame_independent").unwrap();
    object.insert("frame_independant".into(), flag);
    assert!(is_invalid(parse(&typo)));
    let mut quote_typo = structured();
    quote_typo["quotes"][0]["lang"] = json!("de");
    assert!(is_invalid(parse(&quote_typo)));
}

#[test]
fn unknown_keys_inside_structured_values_are_refused() {
    let mut unknown_structured_key = structured();
    unknown_structured_key["structured"]["qualifers"] = json!([]);
    assert!(is_invalid(parse(&unknown_structured_key)));

    let mut unknown_atom_key = structured();
    unknown_atom_key["structured"]["subject"]["language"] = json!("de");
    assert!(is_invalid(parse(&unknown_atom_key)));

    let mut unknown_measure_key = structured();
    unknown_measure_key["structured"]["value"]["value"]["precision"] = json!(2);
    assert!(is_invalid(parse(&unknown_measure_key)));

    let mut unknown_position_date_key = structured();
    unknown_position_date_key["structured"]["position"] = json!({
        "holder": "Messung",
        "given_on": { "year": 2026, "timezone": "UTC" }
    });
    assert!(is_invalid(parse(&unknown_position_date_key)));

    let mut unknown_claim_date_key = structured();
    unknown_claim_date_key["structured"]["value"] = json!({
        "kind": "date",
        "value": { "year": 2026, "timezone": "UTC" }
    });
    assert!(is_invalid(parse(&unknown_claim_date_key)));

    let mut unknown_top_level_position_key = structured();
    unknown_top_level_position_key["position"] = json!({
        "holder": "Messung",
        "given_on": { "year": 2026, "timezone": "UTC" }
    });
    assert!(is_invalid(parse(&unknown_top_level_position_key)));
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
    assert!(is_invalid(quote(&entry)));
    entry.revision = None;
    entry.path = Some("src/lib.rs".into());
    assert!(is_invalid(quote(&entry)));
    entry.revision = Some("0123456789abcdef0123456789abcdef01234567".into());
    let quote = quote(&entry).unwrap();
    assert_eq!(quote.source.ty, SourceType::Repository);
    assert_eq!(quote.source.file.unwrap().path.as_str(), "src/lib.rs");
}
