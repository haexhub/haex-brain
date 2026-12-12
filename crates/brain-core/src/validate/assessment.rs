//! Assessments of an authority: a position with its holder and the date it was given, never a
//! fact however many sources agree (FR-058, FR-060).

use super::failure::ValidationFailure;
use super::position::check_position;
use super::view::QuoteView;
use super::{Checked, Validator};
use crate::claim::{ClaimType, StructuredValue};

pub struct Assessment;

impl Validator for Assessment {
    fn claim_type(&self) -> ClaimType {
        ClaimType::Assessment
    }

    fn check(
        &self,
        view: &QuoteView<'_>,
        claim: &StructuredValue,
    ) -> Result<Checked, Vec<ValidationFailure>> {
        check_position(ClaimType::Assessment, view, claim, true)
    }
}
