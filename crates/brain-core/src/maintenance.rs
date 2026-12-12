//! Routine upkeep as pure decisions (FR-048, FR-050): expired claims, duplicates, pages nobody
//! links to and claims without support. Nothing is deleted and nobody is asked; every finding
//! maps to a visible state the store can write, and the same snapshot always gives the same list.

use std::collections::BTreeMap;

use crate::claim::{Claim, ClaimStatus};
use crate::freshness::{Basis, Freshness, FreshnessPolicy};
use crate::ids::{ClaimId, PageId};
use crate::ports::Timestamp;
use crate::settings::Settings;

/// A claim as upkeep sees it: the header plus what only the store knows.
#[derive(Debug, Clone, Copy)]
pub struct ClaimState<'a> {
    pub claim: &'a Claim,
    /// The later of the recording time and the last revalidation.
    pub confirmed_at: Timestamp,
    /// Number of verified quotes that support the claim.
    pub supports: usize,
    /// Equal keys mean the claims say the same; `None` when the claim has no comparable form.
    pub duplicate_key: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageState {
    pub id: PageId,
    /// Links to the page from other pages and from claims.
    pub inbound_links: usize,
    /// A page that is a starting point (an overview) is not expected to be linked.
    pub entry_point: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Claim(ClaimId),
    Page(PageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Finding {
    Expired { since: Timestamp },
    Duplicate { of: ClaimId },
    UnlinkedPage,
    Unsupported,
}

/// The state a finding is shown as. Each is a safe default: the item stays, is marked, and is
/// handled without a question to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VisibleState {
    /// `recheck` is set; the claim is revalidated or delivered with a warning when it is used.
    Recheck,
    /// Shown as a repeat of an older claim; its support can be attached to that claim.
    Duplicate,
    Unlinked,
    /// Shown as unverified until support exists.
    Unsupported,
}

impl VisibleState {
    pub fn label(&self) -> &'static str {
        match self {
            VisibleState::Recheck => "to be rechecked",
            VisibleState::Duplicate => "duplicate",
            VisibleState::Unlinked => "unlinked",
            VisibleState::Unsupported => "without support",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Decision {
    pub subject: Subject,
    pub finding: Finding,
    pub state: VisibleState,
}

fn is_live(claim: &Claim) -> bool {
    matches!(
        claim.status,
        ClaimStatus::Integrated | ClaimStatus::Disagreeing
    )
}

/// All upkeep decisions for a snapshot, in a fixed order. A claim already marked for recheck is
/// not reported as expired again; the other findings are derived states, recomputed each time.
pub fn decide(
    policy: &FreshnessPolicy,
    settings: &Settings,
    now: Timestamp,
    claims: &[ClaimState],
    pages: &[PageState],
) -> Vec<Decision> {
    let mut decisions = Vec::new();
    let live: Vec<&ClaimState> = claims.iter().filter(|c| is_live(c.claim)).collect();

    for state in &live {
        let claim = state.claim;
        let basis = Basis {
            ty: claim.ty,
            valid_to: claim.valid_to,
            confirmed_at: state.confirmed_at,
        };
        if let Freshness::Expired { since } = policy.assess(settings, &basis, now) {
            if !claim.recheck {
                decisions.push(Decision {
                    subject: Subject::Claim(claim.id),
                    finding: Finding::Expired { since },
                    state: VisibleState::Recheck,
                });
            }
        }
        if state.supports == 0 {
            decisions.push(Decision {
                subject: Subject::Claim(claim.id),
                finding: Finding::Unsupported,
                state: VisibleState::Unsupported,
            });
        }
    }

    let mut by_key: BTreeMap<&str, Vec<&Claim>> = BTreeMap::new();
    for state in &live {
        if let Some(key) = state.duplicate_key {
            by_key.entry(key).or_default().push(state.claim);
        }
    }
    for group in by_key.values() {
        let Some(keep) = group.iter().min_by_key(|c| (c.recorded_at, c.id)) else {
            continue;
        };
        for claim in group.iter().filter(|c| c.id != keep.id) {
            decisions.push(Decision {
                subject: Subject::Claim(claim.id),
                finding: Finding::Duplicate { of: keep.id },
                state: VisibleState::Duplicate,
            });
        }
    }

    for page in pages {
        if page.inbound_links == 0 && !page.entry_point {
            decisions.push(Decision {
                subject: Subject::Page(page.id),
                finding: Finding::UnlinkedPage,
                state: VisibleState::Unlinked,
            });
        }
    }

    decisions.sort();
    decisions.dedup();
    decisions
}

#[cfg(test)]
#[path = "maintenance_tests.rs"]
mod maintenance_tests;
