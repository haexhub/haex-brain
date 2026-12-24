use super::*;
use crate::claim::{Atom, Measure, OrderRelation, PartialDate, Polarity, Position, Value};
use crate::lang::HedgeKind;
use crate::lang::Vocabulary;

fn units() -> UnitTable {
    Vocabulary::builtin().unwrap().units().clone()
}

fn term(text: &str) -> Atom {
    Atom::Term(text.to_owned())
}

fn measured(value: f64, unit: &str) -> StructuredValue {
    StructuredValue::new(
        Atom::Surface("Wasser".into()),
        Some(Atom::Surface("Siedepunkt".into())),
        Value::Measure(Measure {
            value,
            unit: unit.into(),
            uncertainty: None,
        }),
    )
}

fn key(value: &StructuredValue) -> String {
    duplicate_key(&units(), ClaimType::MeasuredValue, value)
}

#[test]
fn the_same_claim_gives_the_same_key() {
    assert_eq!(key(&measured(100.0, "°C")), key(&measured(100.0, "°C")));
}

#[test]
fn case_spacing_and_unicode_form_of_names_do_not_matter() {
    let mut other = measured(100.0, "°C");
    other.subject = Atom::Surface("  WASSER ".into());
    other.property = Some(Atom::Surface("Siede\u{70}unkt".into()));
    assert_eq!(key(&measured(100.0, "°C")), key(&other));
}

#[test]
fn the_same_quantity_in_another_unit_is_the_same_claim() {
    let mut km = measured(1.5, "km");
    let mut m = measured(1500.0, "m");
    km.property = Some(Atom::Surface("Länge".into()));
    m.property = Some(Atom::Surface("Länge".into()));
    assert_eq!(key(&km), key(&m));
    assert_eq!(key(&measured(100.0, "°C")), key(&measured(373.15, "K")));
}

#[test]
fn another_value_unit_dimension_or_uncertainty_is_another_claim() {
    let base = key(&measured(100.0, "°C"));
    assert_ne!(base, key(&measured(99.0, "°C")));
    assert_ne!(base, key(&measured(100.0, "m")));
    let mut uncertain = measured(100.0, "°C");
    if let Value::Measure(m) = &mut uncertain.value {
        m.uncertainty = Some(0.5);
    }
    assert_ne!(base, key(&uncertain));
}

#[test]
fn the_claim_type_is_part_of_the_key() {
    let value = measured(1.0, "m");
    assert_ne!(
        duplicate_key(&units(), ClaimType::MeasuredValue, &value),
        duplicate_key(&units(), ClaimType::Event, &value)
    );
}

#[test]
fn an_unknown_unit_is_compared_as_written() {
    assert_eq!(key(&measured(3.0, "blorp")), key(&measured(3.0, "blorp")));
    assert_ne!(key(&measured(3.0, "blorp")), key(&measured(3.0, "blarp")));
}

#[test]
fn scope_and_qualifiers_count_but_their_order_does_not() {
    let mut a = measured(100.0, "°C");
    a.scope = vec![term("a"), term("b")];
    let mut b = a.clone();
    b.scope = vec![term("b"), term("a")];
    assert_eq!(key(&a), key(&b));
    b.scope = vec![term("a")];
    assert_ne!(key(&a), key(&b));
    let mut c = a.clone();
    c.qualifiers = vec![term("approx")];
    assert_ne!(key(&a), key(&c));
}

#[test]
fn polarity_hedges_and_position_count() {
    let base = key(&measured(1.0, "m"));
    let mut negated = measured(1.0, "m");
    negated.polarity = Polarity::Negated;
    assert_ne!(base, key(&negated));
    let mut hedged = measured(1.0, "m");
    hedged.qualification.insert(HedgeKind::Epistemic);
    assert_ne!(base, key(&hedged));
    let mut held = measured(1.0, "m");
    held.position = Some(Position {
        holder: "Smith".into(),
        given_on: None,
    });
    let mut other_holder = held.clone();
    other_holder.position = Some(Position {
        holder: "Jones".into(),
        given_on: None,
    });
    assert_ne!(base, key(&held));
    assert_ne!(key(&held), key(&other_holder));
}

#[test]
fn every_kind_of_value_has_a_key() {
    let subject = Atom::Surface("x".into());
    let values = [
        Value::Term("a".into()),
        Value::Text("A  b".into()),
        Value::Expression("E = m c^2".into()),
        Value::Date(PartialDate {
            year: 2026,
            month: Some(3),
            day: None,
        }),
        Value::Order {
            relation: OrderRelation::Before,
            other: Atom::Surface("y".into()),
        },
        Value::Steps(vec!["one".into(), "two".into()]),
    ];
    let keys: Vec<String> = values
        .into_iter()
        .map(|v| key(&StructuredValue::new(subject.clone(), None, v)))
        .collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "{keys:?}");
}

#[test]
fn expressions_ignore_spacing_and_steps_keep_their_order() {
    let subject = Atom::Surface("x".into());
    let expression = |text: &str| {
        key(&StructuredValue::new(
            subject.clone(),
            None,
            Value::Expression(text.into()),
        ))
    };
    assert_eq!(expression("E = m c^2"), expression("E=m c^2"));
    let steps = |list: &[&str]| {
        key(&StructuredValue::new(
            subject.clone(),
            None,
            Value::Steps(list.iter().map(|s| (*s).to_owned()).collect()),
        ))
    };
    assert_ne!(steps(&["a", "b"]), steps(&["b", "a"]));
}

#[test]
fn free_text_is_compared_by_its_normal_form() {
    let a = free_text_key(ClaimType::Opinion, "Wasser  kocht\nbei 100 °C.", None);
    assert_eq!(
        a,
        free_text_key(ClaimType::Opinion, "wasser kocht bei 100 °c.", None)
    );
    assert_ne!(
        a,
        free_text_key(ClaimType::Assessment, "wasser kocht bei 100 °c.", None)
    );
}

#[test]
fn free_text_of_another_holder_or_date_is_another_claim() {
    let key = |holder: &str, year: Option<i32>| {
        let position = Position {
            holder: holder.into(),
            given_on: year.map(|year| PartialDate {
                year,
                month: None,
                day: None,
            }),
        };
        free_text_key(ClaimType::Opinion, "Das ist gut.", Some(&position))
    };
    let anna = key("Anna Beispiel", None);
    assert_eq!(anna, key("anna  beispiel", None));
    assert_ne!(anna, key("Ben Beispiel", None));
    assert_ne!(anna, key("Anna Beispiel", Some(2026)));
    assert_ne!(
        anna,
        free_text_key(ClaimType::Opinion, "Das ist gut.", None)
    );
}

fn expression_key(text: &str) -> String {
    key(&StructuredValue::new(
        Atom::Surface("x".into()),
        None,
        Value::Expression(text.into()),
    ))
}

#[test]
fn expressions_the_validator_tells_apart_have_different_keys() {
    assert_ne!(expression_key("E=m*c^2"), expression_key("e=m*c^2"));
    assert_ne!(expression_key("x\u{b2}"), expression_key("x2"));
    assert_ne!(expression_key("E = m c"), expression_key("E = mc"));
    assert_ne!(expression_key("x = 1 0"), expression_key("x = 10"));
    assert_ne!(expression_key("\u{3a9} = 1"), expression_key("\u{3c9} = 1"));
}

#[test]
fn expressions_the_validator_treats_as_equal_have_equal_keys() {
    assert_eq!(expression_key("E = m c^2"), expression_key("E=m c^2"));
    assert_eq!(expression_key("E = m c^2"), expression_key("E  =  m\tc^2"));
    assert_eq!(expression_key("x\u{b2}"), expression_key("x^2"));
}

#[test]
fn scope_items_with_separators_cannot_collide_with_two_items() {
    let mut one = measured(1.0, "m");
    one.scope = vec![Atom::Surface("a;surface:b".into())];
    let mut two = measured(1.0, "m");
    two.scope = vec![Atom::Surface("a".into()), Atom::Surface("b".into())];
    assert_ne!(key(&one), key(&two));
    one.scope = vec![Atom::Surface("a,b".into())];
    two.scope = vec![Atom::Surface("a".into()), Atom::Surface("b".into())];
    assert_ne!(key(&one), key(&two));
    let steps = |list: &[&str]| {
        key(&StructuredValue::new(
            Atom::Surface("x".into()),
            None,
            Value::Steps(list.iter().map(|s| (*s).to_owned()).collect()),
        ))
    };
    assert_ne!(steps(&["a", "b"]), steps(&["a:1:b"]));
    assert_ne!(steps(&["1:a"]), steps(&["1", "a"]));
    let mut first = measured(1.0, "m");
    first.subject = Atom::Surface("a".into());
    first.property = Some(Atom::Surface("b".into()));
    let mut second = measured(1.0, "m");
    second.subject = Atom::Surface("a".into());
    second.property = None;
    second.qualifiers = vec![Atom::Surface("b".into())];
    assert_ne!(key(&first), key(&second));
}

#[test]
fn opposing_or_inclusive_bounds_on_one_value_are_different_claims() {
    use crate::lang::BoundRelation;
    let bounded = |relation: BoundRelation| {
        let mut claim = measured(5.0, "kg");
        claim.qualification.insert(HedgeKind::Bound);
        claim.bound_qualifiers.insert(relation);
        claim
    };
    let below = key(&bounded(BoundRelation::LessThan));
    let above = key(&bounded(BoundRelation::GreaterThan));
    assert_ne!(below, above);
    assert_ne!(below, key(&bounded(BoundRelation::AtMost)));
    assert_ne!(above, key(&bounded(BoundRelation::AtLeast)));
    assert_eq!(below, key(&bounded(BoundRelation::LessThan)));
}

#[test]
fn an_unrepresentable_unit_scale_keeps_different_values_apart() {
    // `km^-200` underflows to a zero scale: it must stay an unknown unit, not collapse values.
    assert_ne!(
        key(&measured(5.0, "km^-200")),
        key(&measured(7.0, "km^-200"))
    );
}
