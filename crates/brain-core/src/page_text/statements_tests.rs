use uuid::Uuid;

use super::super::{parse, Statement};
use crate::ids::ClaimId;
use crate::lang::{SentenceRules, Vocabulary};

const CLAIM_A: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e5f";
const CLAIM_B: &str = "0192f1d6-7c1a-7b3e-9d6e-5a1c2b3d4e60";

fn rules() -> SentenceRules {
    Vocabulary::builtin()
        .unwrap()
        .language("de")
        .unwrap()
        .sentences
        .clone()
}

fn id(text: &str) -> ClaimId {
    ClaimId::from_uuid(Uuid::parse_str(text).unwrap())
}

fn statements(text: &str) -> Vec<Statement> {
    parse(text, &rules()).unwrap().statements
}

/// The source text of every statement, so a test reads what was cut.
fn cut(text: &str) -> Vec<&str> {
    statements(text)
        .iter()
        .map(|statement| &text[statement.range.clone()])
        .collect()
}

#[test]
fn the_sentences_of_a_paragraph_are_statements() {
    assert_eq!(
        cut("Erster Satz. Zweiter Satz!\n\nDritter Absatz."),
        ["Erster Satz.", "Zweiter Satz!", "Dritter Absatz."]
    );
}

#[test]
fn the_sentences_of_list_items_are_statements() {
    assert_eq!(
        cut("- Eins ist da.\n- Zwei auch. Drei folgt.\n\n1. Vier ist es."),
        ["Eins ist da.", "Zwei auch.", "Drei folgt.", "Vier ist es."]
    );
}

#[test]
fn a_nested_list_item_is_cut_once() {
    assert_eq!(
        cut("- Außen ist es.\n  - Innen ist es.\n"),
        ["Außen ist es.", "Innen ist es."]
    );
}

#[test]
fn a_parent_list_item_can_continue_after_its_child() {
    assert_eq!(
        cut("- Parent before.\n  - Child sentence.\n  Parent after."),
        ["Parent before.", "Child sentence.", "Parent after."]
    );
}

#[test]
fn a_statement_range_lies_on_the_page_text_and_keeps_its_markup() {
    let text = "Das ist **wichtig**. Und das *auch*.";
    assert_eq!(cut(text), ["Das ist **wichtig**.", "Und das *auch*."]);
}

#[test]
fn closing_inline_markdown_delimiters_stay_with_their_sentence() {
    let text = format!("**Own note.** Beleg {{{{claim:{CLAIM_A}}}}}.");
    let result = statements(&text);
    let expected_claim = format!("Beleg {{{{claim:{CLAIM_A}}}}}.");
    assert_eq!(cut(&text), ["**Own note.**", expected_claim.as_str()]);
    assert!(result[0].claim_ids.is_empty());
    assert_eq!(result[1].claim_ids, [id(CLAIM_A)]);
}

#[test]
fn headings_tables_and_code_carry_no_statement() {
    let text = "# Eine Überschrift.\n\n| a | b |\n|---|---|\n| Zelle eins. | Zelle zwei. |\n\n```\nCode. Mehr Code.\n```\n\n    Eingerückt. Code.\n";
    assert!(statements(text).is_empty(), "{:?}", cut(text));
}

#[test]
fn a_metadata_block_carries_no_statement() {
    assert_eq!(
        cut("---\ntitle: Ein Satz. Zwei.\n---\n\nText hier."),
        ["Text hier."]
    );
}

#[test]
fn a_claim_reference_belongs_to_its_sentence() {
    let text = format!("Erster Satz {{{{claim:{CLAIM_A}}}}}. Zweiter Satz.");
    let result = statements(&text);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].claim_ids, [id(CLAIM_A)]);
    assert!(result[1].claim_ids.is_empty());
}

#[test]
fn a_reference_is_never_cut_off_its_sentence_by_a_mark_before_it() {
    let text = format!("Das gilt bei z. B. Wasser {{{{claim:{CLAIM_A}}}}}. Danach nichts.");
    let result = statements(&text);
    assert_eq!(result[0].claim_ids, [id(CLAIM_A)]);
}

#[test]
fn a_claim_marker_after_the_final_mark_stays_in_the_sentence_it_follows() {
    for ending in [".", "!", "?"] {
        let text = format!("Das ist belegt{ending} {{{{claim:{CLAIM_A}}}}}\n");
        let result = statements(&text);
        assert_eq!(result.len(), 1, "{ending}: {result:?}");
        assert_eq!(result[0].claim_ids, [id(CLAIM_A)]);
        assert!(text[result[0].range.clone()].contains(&format!("{{{{claim:{CLAIM_A}}}}}")));
    }
}

#[test]
fn an_embedded_claim_counts_as_a_reference_of_its_sentence() {
    let text = format!("Siehe den Beleg ![[claim:{CLAIM_B}]] dazu.");
    let result = statements(&text);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].claim_ids, [id(CLAIM_B)]);
}

#[test]
fn two_references_in_one_sentence_come_in_order_without_repeats() {
    let text = format!(
        "Beides {{{{claim:{CLAIM_B}}}}} stimmt {{{{claim:{CLAIM_A}}}}} und {{{{claim:{CLAIM_B}}}}}."
    );
    assert_eq!(statements(&text)[0].claim_ids, [id(CLAIM_B), id(CLAIM_A)]);
}

#[test]
fn link_text_is_protected_so_a_dot_in_a_title_does_not_end_the_sentence() {
    let text = "Siehe [[Dr. Müller]] für mehr. Danach folgt Text.";
    assert_eq!(
        cut(text),
        ["Siehe [[Dr. Müller]] für mehr.", "Danach folgt Text."]
    );
}

#[test]
fn the_text_of_a_plain_link_is_protected() {
    let text = "Lies [Ende. Danach](https://example.org) jetzt. Fertig.";
    assert_eq!(
        cut(text),
        ["Lies [Ende. Danach](https://example.org) jetzt.", "Fertig."]
    );
}

#[test]
fn a_code_span_is_protected() {
    let text = "Rufe `a. B` auf. Fertig.";
    assert_eq!(cut(text), ["Rufe `a. B` auf.", "Fertig."]);
}

#[test]
fn a_sentence_without_a_reference_has_none() {
    let result = statements("Nur eine eigene Notiz.");
    assert_eq!(result.len(), 1);
    assert!(result[0].claim_ids.is_empty());
}

#[test]
fn statements_come_in_text_order() {
    let result = statements("- Eins.\n  - Zwei.\n- Drei.\n\nVier.");
    let starts: Vec<_> = result.iter().map(|s| s.range.start).collect();
    let mut sorted = starts.clone();
    sorted.sort_unstable();
    assert_eq!(starts, sorted);
}

#[test]
fn a_claim_alone_in_its_block_does_not_verify_the_block_before() {
    let text = format!("Eine eigene Notiz.\n\n{{{{claim:{CLAIM_A}}}}}");
    let found = statements(&text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].claim_ids, []);
    assert_eq!(found[1].claim_ids, [id(CLAIM_A)]);
}
