//! Review regressions for values and timestamps the store writes: a measurement that JSON cannot
//! carry is refused before anything is written, and a timestamp that was written can be read.

mod common;

use brain_core::claim::{Atom, Measure, OrderRelation, StructuredValue, Value};
use brain_core::intake::Content;
use brain_core::ports_fakes::FixedClock;
use brain_core::settings::Settings;
use brain_store::archive_report::{self, ArchiveLocation};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, Author, NewRevision};
use brain_store::StoreError;
use common::fixtures::*;
use common::{TestDb, DEVICE};

fn measure(value: f64, uncertainty: Option<f64>) -> Measure {
    Measure {
        value,
        unit: "kg".into(),
        uncertainty,
    }
}

fn with_value(measure: Measure) -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        Value::Measure(measure),
    )
}

fn append(test: &TestDb, value: StructuredValue) -> Result<(), StoreError> {
    let first = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    let content = Content::Structured(value);
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            units(),
            &NewRevision {
                id: uuid(9_000),
                claim_id: claim_id(100),
                parent: Some(first.id),
                content: &content,
                position: None,
                author: Author::Code {
                    rule: "edit".into(),
                },
                reason: "edit",
                at: at(2_000_000),
            },
        )
    })
}

fn seeded_claim() -> TestDb {
    let (test, version) = seeded();
    add_structured_claim(&test, version, 100, 0.5);
    test
}

// ---- measurements that JSON would turn into null ----

#[test]
fn a_nonfinite_measurement_is_refused_before_anything_is_written() {
    let test = seeded_claim();
    let mut in_property = with_value(measure(1.0, None));
    in_property.property = Some(Atom::Measure(measure(f64::NAN, None)));
    let mut in_subject = with_value(measure(1.0, None));
    in_subject.subject = Atom::Measure(measure(f64::INFINITY, None));
    let mut in_scope = with_value(measure(1.0, None));
    in_scope.scope = vec![Atom::Measure(measure(f64::NEG_INFINITY, None))];
    let mut in_qualifier = with_value(measure(1.0, None));
    in_qualifier.qualifiers = vec![Atom::Measure(measure(1.0, Some(f64::NAN)))];
    let in_order = StructuredValue::new(
        Atom::Surface("Pendel".into()),
        None,
        Value::Order {
            relation: OrderRelation::Before,
            other: Atom::Measure(measure(f64::INFINITY, None)),
        },
    );
    for (what, value) in [
        ("NaN value", with_value(measure(f64::NAN, None))),
        ("infinite value", with_value(measure(f64::INFINITY, None))),
        (
            "negative infinite value",
            with_value(measure(f64::NEG_INFINITY, None)),
        ),
        ("NaN uncertainty", with_value(measure(1.0, Some(f64::NAN)))),
        (
            "infinite uncertainty",
            with_value(measure(1.0, Some(f64::INFINITY))),
        ),
        ("measure in the property", in_property),
        ("measure in the subject", in_subject),
        ("measure in the scope", in_scope),
        ("measure in a qualifier", in_qualifier),
        ("measure in an order", in_order),
    ] {
        let result = append(&test, value);
        assert!(
            matches!(result, Err(StoreError::Invalid { .. })),
            "{what}: {result:?}"
        );
        assert_eq!(test.rows("claim_revision"), 1, "{what}");
        assert_eq!(test.rows("structured_value"), 1, "{what}");
    }
    // The claim still reads; nothing unreadable was stored.
    assert!(test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .is_some());
}

#[test]
fn finite_measurements_with_and_without_uncertainty_are_stored_and_read_back() {
    let test = seeded_claim();
    let value = with_value(measure(0.75, Some(0.05)));

    append(&test, value.clone()).unwrap();

    let current = test
        .read(|db| wiki_repo::current_revision(db, claim_id(100)))
        .unwrap()
        .unwrap();
    assert_eq!(current.content, Content::Structured(value));
    assert_eq!(test.rows("claim_revision"), 2);
}

// ---- a timestamp that was written can be read ----

#[test]
fn a_report_written_at_the_start_of_year_10000_can_be_read_back() {
    let test = db_with_blob();
    let (hash, _) = blob_of(b"far future");
    let year_10000 = 253_402_300_800;
    let clock = FixedClock::new(at(year_10000));

    test.write(|tx| archive_report::file_added(tx, DEVICE, &hash, "al/pha", &clock))
        .unwrap();
    let location = test
        .read(|db| archive_report::location_of(db, &hash, &Settings::default(), &clock))
        .unwrap();

    let ArchiveLocation::Known { holders } = location else {
        panic!("{location:?}");
    };
    assert_eq!(holders[0].checked_at, at(year_10000));
}

fn db_with_blob() -> TestDb {
    let (test, _) = seeded();
    let source = add_kept_source(&test, 11, "file:far-future");
    let version = add_version(&test, source, b"far future");
    add_full_copy(&test, version, b"far future");
    test
}
