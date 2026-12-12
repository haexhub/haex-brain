use crate::claim::{ClaimType, OrderRelation, PartialDate, StructuredValue, Value};
use crate::validate::test_helpers_tests::*;
use crate::validate::{Part, Validated, ValidationFailure};

fn run(
    claim: &StructuredValue,
    quote: &str,
    lang: &str,
) -> Result<Validated, Vec<ValidationFailure>> {
    crate::validate::test_helpers_tests::run(ClaimType::Event, claim, quote, lang)
}

fn on(subject: &str, year: i32, month: Option<u8>, day: Option<u8>) -> StructuredValue {
    StructuredValue::new(
        surface(subject),
        None,
        Value::Date(PartialDate { year, month, day }),
    )
}

#[test]
fn a_date_bound_to_the_event_is_accepted_in_both_languages() {
    run(
        &on("Version 2.0", 2026, Some(3), Some(12)),
        "Am 12. März 2026 wurde die Version 2.0 veröffentlicht.",
        "de",
    )
    .unwrap();
    run(
        &on("version 2.0", 2026, Some(3), Some(12)),
        "On March 12, 2026 version 2.0 was released.",
        "en",
    )
    .unwrap();
}

#[test]
fn a_coarser_date_than_the_quote_gives_is_supported_a_finer_one_is_not() {
    let quote = "Am 12. März 2026 wurde die Version 2.0 veröffentlicht.";
    run(&on("Version 2.0", 2026, None, None), quote, "de").unwrap();
    run(&on("Version 2.0", 2026, Some(3), None), quote, "de").unwrap();
    assert!(run(&on("Version 2.0", 2026, Some(3), Some(13)), quote, "de").is_err());
    let year_only = "Die Version 2.0 erschien 2026.";
    assert!(run(&on("Version 2.0", 2026, Some(3), None), year_only, "de").is_err());
}

#[test]
fn another_date_is_not_supported() {
    let quote = "Am 12. März 2026 wurde die Version 2.0 veröffentlicht.";
    let found = run(&on("Version 2.0", 2025, Some(3), Some(12)), quote, "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Date,
                ..
            }]
        ),
        "{found:?}"
    );
}

#[test]
fn the_date_must_belong_to_the_named_event() {
    let quote = "Version 1.0 erschien am 2020-01-02, Version 2.0 erschien am 2026-03-12.";
    run(&on("Version 2.0", 2026, Some(3), Some(12)), quote, "de").unwrap();
    let found = run(&on("Version 2.0", 2020, Some(1), Some(2)), quote, "de").unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NotBound { .. }]),
        "{found:?}"
    );
}

#[test]
fn an_unnamed_event_is_not_supported() {
    let quote = "Am 12. März 2026 wurde die Version 2.0 veröffentlicht.";
    let found = run(&on("Version 3.0", 2026, Some(3), Some(12)), quote, "de").unwrap_err();
    assert!(
        matches!(
            &found[..],
            [ValidationFailure::Unsupported {
                part: Part::Subject,
                ..
            }]
        ),
        "{found:?}"
    );
}

fn order(subject: &str, relation: OrderRelation, other: &str) -> StructuredValue {
    StructuredValue::new(
        surface(subject),
        None,
        Value::Order {
            relation,
            other: surface(other),
        },
    )
}

#[test]
fn the_order_of_two_events_is_bound_to_the_right_events() {
    let en = "The compiler was released before the runtime.";
    run(
        &order("compiler", OrderRelation::Before, "runtime"),
        en,
        "en",
    )
    .unwrap();
    assert!(run(
        &order("runtime", OrderRelation::Before, "compiler"),
        en,
        "en"
    )
    .is_err());
    assert!(run(
        &order("compiler", OrderRelation::After, "runtime"),
        en,
        "en"
    )
    .is_err());
    run(
        &order("runtime", OrderRelation::After, "compiler"),
        en,
        "en",
    )
    .unwrap();

    let de = "Der Compiler erschien vor der Laufzeitumgebung.";
    run(
        &order("Compiler", OrderRelation::Before, "Laufzeitumgebung"),
        de,
        "de",
    )
    .unwrap();
    assert!(run(
        &order("Compiler", OrderRelation::After, "Laufzeitumgebung"),
        de,
        "de"
    )
    .is_err());
}

#[test]
fn an_order_stated_with_the_cue_first_is_read_the_other_way_round() {
    let quote = "After the compiler, the runtime was released.";
    run(
        &order("runtime", OrderRelation::After, "compiler"),
        quote,
        "en",
    )
    .unwrap();
    assert!(run(
        &order("runtime", OrderRelation::Before, "compiler"),
        quote,
        "en"
    )
    .is_err());
}

#[test]
fn a_denied_order_cannot_be_stored_as_the_order() {
    let quote = "The compiler was not released before the runtime.";
    let found = run(
        &order("compiler", OrderRelation::Before, "runtime"),
        quote,
        "en",
    )
    .unwrap_err();
    assert!(
        matches!(&found[..], [ValidationFailure::NegationDropped { .. }]),
        "{found:?}"
    );
}
