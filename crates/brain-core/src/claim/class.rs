//! Class, kind and release of a claim, and the rule that ties them together (FR-058).

use serde::{Deserialize, Serialize};

use super::ClaimType;
use crate::error::ClaimKindError;

/// Whether a claim has a language-neutral structure (`structured`) or is prose (`free_text`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimClass {
    Structured,
    FreeText,
}

/// A fact can be verified independently of anyone's belief; a position is someone's statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    Fact,
    Position,
}

/// Set only by the user; marks a fact that did not pass the mechanical checks of its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactRelease {
    None,
    UserReleased,
}

impl ClaimKind {
    /// The kind a claim gets from its class, type and release. An assessment or opinion is
    /// always a position and a release cannot change that; a free-text claim is a fact only
    /// when the user released it.
    pub fn determine(
        class: ClaimClass,
        ty: ClaimType,
        release: FactRelease,
    ) -> Result<Self, ClaimKindError> {
        if ty.is_position_type() {
            return match release {
                FactRelease::None => Ok(Self::Position),
                FactRelease::UserReleased => Err(ClaimKindError::PositionTypeAsFact(ty)),
            };
        }
        match (class, release) {
            (ClaimClass::Structured, _) | (_, FactRelease::UserReleased) => Ok(Self::Fact),
            (ClaimClass::FreeText, FactRelease::None) => Ok(Self::Position),
        }
    }

    /// "Kind `fact` requires `class = structured` or `fact_release = user_released` and never
    /// type `assessment` or `opinion`."
    pub fn check(
        self,
        class: ClaimClass,
        ty: ClaimType,
        release: FactRelease,
    ) -> Result<(), ClaimKindError> {
        if self == Self::Position {
            return match (ty.is_position_type(), release) {
                (true, FactRelease::UserReleased) => Err(ClaimKindError::PositionTypeAsFact(ty)),
                _ => Ok(()),
            };
        }
        if ty.is_position_type() {
            return Err(ClaimKindError::PositionTypeAsFact(ty));
        }
        if class == ClaimClass::FreeText && release == FactRelease::None {
            return Err(ClaimKindError::FactNeedsStructureOrRelease);
        }
        Ok(())
    }
}
