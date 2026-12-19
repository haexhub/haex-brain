use brain_core::claim::{Atom, Measure, StructuredValue, Value as ClaimValue};

use super::*;

#[test]
fn a_structured_value_is_shown_with_subject_property_and_unit() {
    let mut value = StructuredValue::new(
        Atom::Surface("Pendel".into()),
        Some(Atom::Term("mass".into())),
        ClaimValue::Measure(Measure {
            value: 0.5,
            unit: "kg".into(),
            uncertainty: Some(0.01),
        }),
    );
    assert_eq!(structured(&value), "Pendel / mass: 0.5 kg ± 0.01");

    value.polarity = brain_core::claim::Polarity::Negated;
    value
        .qualifiers
        .push(Atom::Surface("unter üblichen Bedingungen".into()));
    value
        .bound_qualifiers
        .insert(brain_core::lang::BoundRelation::AtLeast);
    value
        .qualification
        .insert(brain_core::lang::HedgeKind::Reported);
    assert_eq!(
        structured(&value),
        "not Pendel / mass: ≥ 0.5 kg ± 0.01 (qualifiers: unter üblichen Bedingungen) (qualification: reported)"
    );
}
