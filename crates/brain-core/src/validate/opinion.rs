//! Opinions: a position attributed to its holder, a person, an institution or a school of
//! thought; differing opinions on one question are legitimate (FR-054).

use super::failure::ValidationFailure;
use super::position::check_position;
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, StructuredValue};

pub struct Opinion;

impl Validator for Opinion {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Opinion
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        check_position(ClaimType::Opinion, view, claim, false)
    }
}
