//! Shared builders for the conflict tests.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use uuid::Uuid;

use super::{ComparedClaim, Finding, Rules};
use crate::claim::{Atom, ClaimKind, ClaimType, Measure, StructuredValue, Value};
use crate::ids::{ClaimId, PageId};
use crate::lang::Vocabulary;
use crate::ports::Timestamp;

pub fn rules(confirmed_frames: &BTreeSet<PageId>) -> Rules<'_> {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    Rules {
        units: VOCABULARY
            .get_or_init(|| Vocabulary::builtin().unwrap())
            .units(),
        confirmed_frames,
    }
}

pub fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

pub fn id(n: u128) -> ClaimId {
    ClaimId::from_uuid(Uuid::from_u128(n))
}

pub fn frames(ids: &[u128]) -> BTreeSet<PageId> {
    ids.iter()
        .map(|n| PageId::from_uuid(Uuid::from_u128(*n)))
        .collect()
}

pub fn measure(value: f64, unit: &str) -> Value {
    Value::Measure(Measure {
        value,
        unit: unit.into(),
        uncertainty: None,
    })
}

/// "The boiling point of water is `value`", a fact without frame, scope or period.
pub fn boiling(n: u128, value: Value) -> ComparedClaim {
    ComparedClaim {
        id: id(n),
        ty: ClaimType::MeasuredValue,
        kind: ClaimKind::Fact,
        value: Some(StructuredValue::new(
            Atom::Surface("Wasser".into()),
            Some(Atom::Surface("Siedepunkt".into())),
            value,
        )),
        frames: BTreeSet::new(),
        valid_from: None,
        valid_to: None,
    }
}

pub fn celsius(n: u128, value: f64) -> ComparedClaim {
    boiling(n, measure(value, "°C"))
}

pub fn free_text(n: u128, ty: ClaimType) -> ComparedClaim {
    ComparedClaim {
        ty,
        kind: ClaimKind::Position,
        value: None,
        ..celsius(n, 0.0)
    }
}

pub fn edit(mut claim: ComparedClaim, change: impl FnOnce(&mut StructuredValue)) -> ComparedClaim {
    change(claim.value.as_mut().expect("a structured claim"));
    claim
}

pub fn disagreement(finding: Finding) -> super::Disagreement {
    match finding {
        Finding::Disagreement(found) => found,
        Finding::Scoped(found) => panic!("expected a disagreement, got {found:?}"),
    }
}
