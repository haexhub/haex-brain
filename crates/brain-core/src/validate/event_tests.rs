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
fn a_colon_after_following_marks_an_enumeration() {
    let claim = order("launch", OrderRelation::After, "shutdown");
    assert!(run(
        &claim,
        "The launch report lists everything following: shutdown details.",
        "en"
    )
    .is_err());
    run(&claim, "The launch occurred following shutdown.", "en").unwrap();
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

#[test]
fn a_german_attribution_with_nach_is_not_a_temporal_order() {
    let quote =
        "Die Eröffnung beginnt nach Angaben von Beteiligten gleichzeitig mit dem Abschluss.";
    let mut claim = order("Eröffnung", OrderRelation::After, "Abschluss");
    claim.qualification.insert(crate::lang::HedgeKind::Reported);
    assert!(run(&claim, quote, "de").is_err());
    claim.qualification.clear();
    assert!(run(&claim, quote, "de").is_err());
    run(
        &order("Eröffnung", OrderRelation::After, "Abschluss"),
        "Die Eröffnung erfolgte nach dem Abschluss.",
        "de",
    )
    .unwrap();
    run(
        &order("Eröffnung", OrderRelation::After, "Abschluss"),
        "Nach dem Abschluss erfolgte die Eröffnung.",
        "de",
    )
    .unwrap();
    run(
        &order("Abschluss", OrderRelation::After, "Eröffnung"),
        "Nach der Eröffnung erfolgte der Abschluss.",
        "de",
    )
    .unwrap();
}

#[test]
fn an_enumerating_following_is_not_a_temporal_order() {
    let quote = "The launch report lists the following: shutdown details.";
    assert!(run(
        &order("launch", OrderRelation::After, "shutdown"),
        quote,
        "en"
    )
    .is_err());
    run(
        &order("launch", OrderRelation::After, "shutdown"),
        "The launch occurred following the shutdown.",
        "en",
    )
    .unwrap();
    assert!(run(
        &order("Bericht", OrderRelation::After, "Abschluss"),
        "Der Bericht nennt Folgendes: Details zum Abschluss.",
        "de"
    )
    .is_err());
}

#[test]
fn a_leading_cue_binds_only_the_events_it_relates() {
    let quote =
        "The compiler was released before the runtime, and the documentation was published.";
    assert!(run(
        &order("documentation", OrderRelation::Before, "runtime"),
        quote,
        "en"
    )
    .is_err());
    run(
        &order("compiler", OrderRelation::Before, "runtime"),
        quote,
        "en",
    )
    .unwrap();
    let de = "Der Compiler erschien vor der Laufzeit, und die Dokumentation wurde veröffentlicht.";
    assert!(run(
        &order("Dokumentation", OrderRelation::Before, "Laufzeit"),
        de,
        "de"
    )
    .is_err());
    run(
        &order("Laufzeit", OrderRelation::After, "Compiler"),
        "Nach dem Compiler wurde die Laufzeit veröffentlicht.",
        "de",
    )
    .unwrap();
}

#[test]
fn a_cue_in_an_unrelated_sentence_does_not_hide_the_valid_one() {
    run(
        &order("runtime", OrderRelation::After, "compiler"),
        "After lunch. After the compiler, the runtime was released.",
        "en",
    )
    .unwrap();
    run(
        &order("Laufzeit", OrderRelation::After, "Compiler"),
        "Nach dem Mittagessen. Nach dem Compiler wurde die Laufzeit veröffentlicht.",
        "de",
    )
    .unwrap();
    assert!(run(
        &order("runtime", OrderRelation::After, "compiler"),
        "After lunch. The runtime was released. The compiler was tested.",
        "en"
    )
    .is_err());
}

#[test]
fn a_quantity_is_not_the_date_of_an_event() {
    let claim = on("shipment", 1500, None, None);
    assert!(run(&claim, "The shipment carried 1500 kg of cargo.", "en").is_err());
    let claim = on("Lieferung", 1500, None, None);
    assert!(run(&claim, "Die Lieferung wog 1500 kg.", "de").is_err());
    run(
        &on("shipment", 1969, None, None),
        "The shipment arrived in 1969.",
        "en",
    )
    .unwrap();
}

#[test]
fn the_second_of_two_adjacent_iso_dates_is_supported() {
    let quote = "2020-01 2021-02 marked the migration.";
    run(&on("migration", 2021, Some(2), None), quote, "en").unwrap();
    let quote = "Die Migration begann 2020-01 2021-02 wurde sie abgeschlossen.";
    run(&on("Migration", 2020, Some(1), None), quote, "de").unwrap();
}

#[test]
fn an_order_belongs_to_the_event_in_the_clause_of_its_cue() {
    let quote = "The compiler was announced, the runtime was released before the library.";
    let claim = |subject| order(subject, OrderRelation::Before, "library");
    run(&claim("runtime"), quote, "en").unwrap();
    assert!(run(&claim("compiler"), quote, "en").is_err());
}

#[test]
fn a_cue_that_opens_its_clause_places_the_event_right_before_it() {
    let before = |subject, other| order(subject, OrderRelation::Before, other);
    let quote = "Die Gründung erfolgte, bevor der Krieg begann.";
    run(&before("Gründung", "Krieg"), quote, "de").unwrap();
    let quote = "Der Umzug begann, die Gründung erfolgte, bevor der Krieg begann.";
    run(&before("Gründung", "Krieg"), quote, "de").unwrap();
    assert!(run(&before("Umzug", "Krieg"), quote, "de").is_err());
    let quote = "The compiler came after the runtime, before the library.";
    assert!(run(&before("runtime", "library"), quote, "en").is_err());
}
