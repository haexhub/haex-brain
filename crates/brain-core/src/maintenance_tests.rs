use super::*;
use crate::claim::{Claim, ClaimClass, ClaimKind, ClaimStatus, ClaimType, FactRelease};
use crate::freshness::FreshnessPolicy;
use crate::ids::{ClaimId, PageId};
use crate::ports::Timestamp;
use crate::settings::Settings;
use uuid::Uuid;

const DAY: i64 = 86_400;

fn at(days: i64) -> Timestamp {
    Timestamp::from_unix_seconds(days * DAY)
}

fn claim_id(n: u128) -> ClaimId {
    ClaimId::from_uuid(Uuid::from_u128(n))
}

fn page_id(n: u128) -> PageId {
    PageId::from_uuid(Uuid::from_u128(n))
}

fn claim(n: u128, ty: ClaimType, recorded_days: i64) -> Claim {
    let mut claim = Claim::new(
        claim_id(n),
        page_id(1),
        ClaimClass::Structured,
        ty,
        ClaimKind::Fact,
        FactRelease::None,
    )
    .unwrap();
    claim.status = ClaimStatus::Integrated;
    claim.recorded_at = Some(at(recorded_days));
    claim
}

fn state(claim: &Claim) -> ClaimState<'_> {
    ClaimState {
        claim,
        confirmed_at: claim.recorded_at.unwrap(),
        supports: 1,
        duplicate_key: None,
    }
}

fn run(claims: &[ClaimState], pages: &[PageState], now_days: i64) -> Vec<Decision> {
    decide(
        &FreshnessPolicy::builtin().unwrap(),
        &Settings::default(),
        at(now_days),
        claims,
        pages,
    )
}

// Expired claims

#[test]
fn an_expired_claim_is_marked_for_recheck_and_stays() {
    let old = claim(1, ClaimType::MeasuredValue, 0);
    let decisions = run(&[state(&old)], &[], 10_000);
    assert_eq!(
        decisions,
        vec![Decision {
            subject: Subject::Claim(claim_id(1)),
            finding: Finding::Expired { since: at(730) },
            state: VisibleState::Recheck,
        }]
    );
}

#[test]
fn a_fresh_claim_and_a_definition_raise_nothing() {
    let fresh = claim(1, ClaimType::MeasuredValue, 9_990);
    let definition = claim(2, ClaimType::Definition, 0);
    assert!(run(&[state(&fresh), state(&definition)], &[], 10_000).is_empty());
}

#[test]
fn an_explicit_end_of_validity_expires_a_definition() {
    let mut ended = claim(1, ClaimType::Definition, 0);
    ended.valid_to = Some(at(5));
    let decisions = run(&[state(&ended)], &[], 10);
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].finding, Finding::Expired { since: at(5) });
}

#[test]
fn a_claim_already_marked_for_recheck_is_not_reported_again() {
    let mut old = claim(1, ClaimType::MeasuredValue, 0);
    old.recheck = true;
    assert!(run(&[state(&old)], &[], 10_000).is_empty());
}

#[test]
fn proposed_and_retired_claims_are_left_alone() {
    let mut proposed = claim(1, ClaimType::MeasuredValue, 0);
    proposed.status = ClaimStatus::Proposed;
    let mut retired = claim(2, ClaimType::MeasuredValue, 0);
    retired.status = ClaimStatus::Retired;
    assert!(run(&[state(&proposed), state(&retired)], &[], 10_000).is_empty());
}

#[test]
fn a_disagreeing_claim_can_expire() {
    let mut old = claim(1, ClaimType::Event, 0);
    old.status = ClaimStatus::Disagreeing;
    assert_eq!(run(&[state(&old)], &[], 10_000).len(), 1);
}

// Duplicates

fn keyed<'a>(claim: &'a Claim, key: &'a str) -> ClaimState<'a> {
    ClaimState {
        duplicate_key: Some(key),
        ..state(claim)
    }
}

#[test]
fn the_older_of_two_equal_claims_is_kept_and_the_other_points_to_it() {
    let first = claim(7, ClaimType::Definition, 1);
    let second = claim(3, ClaimType::Definition, 2);
    let decisions = run(&[keyed(&second, "k"), keyed(&first, "k")], &[], 10);
    assert_eq!(
        decisions,
        vec![Decision {
            subject: Subject::Claim(claim_id(3)),
            finding: Finding::Duplicate { of: claim_id(7) },
            state: VisibleState::Duplicate,
        }]
    );
}

#[test]
fn equal_recording_times_fall_back_to_the_smaller_id() {
    let a = claim(1, ClaimType::Definition, 1);
    let b = claim(2, ClaimType::Definition, 1);
    let decisions = run(&[keyed(&b, "k"), keyed(&a, "k")], &[], 10);
    assert_eq!(decisions[0].subject, Subject::Claim(claim_id(2)));
    assert_eq!(decisions[0].finding, Finding::Duplicate { of: claim_id(1) });
}

#[test]
fn different_keys_missing_keys_and_retired_claims_are_no_duplicates() {
    let a = claim(1, ClaimType::Definition, 1);
    let b = claim(2, ClaimType::Definition, 2);
    let mut retired = claim(3, ClaimType::Definition, 3);
    retired.status = ClaimStatus::Retired;
    assert!(run(&[keyed(&a, "x"), keyed(&b, "y")], &[], 10).is_empty());
    assert!(run(&[state(&a), state(&b)], &[], 10).is_empty());
    assert!(run(&[keyed(&a, "x"), keyed(&retired, "x")], &[], 10).is_empty());
}

#[test]
fn three_equal_claims_all_point_to_the_oldest() {
    let a = claim(1, ClaimType::Definition, 1);
    let b = claim(2, ClaimType::Definition, 2);
    let c = claim(3, ClaimType::Definition, 3);
    let decisions = run(&[keyed(&c, "k"), keyed(&a, "k"), keyed(&b, "k")], &[], 10);
    let targets: Vec<_> = decisions.iter().map(|d| d.finding).collect();
    assert_eq!(
        targets,
        vec![
            Finding::Duplicate { of: claim_id(1) },
            Finding::Duplicate { of: claim_id(1) }
        ]
    );
}

// Unlinked pages and unsupported claims

#[test]
fn a_page_nobody_links_to_is_flagged_but_an_entry_point_is_not() {
    let pages = [
        PageState {
            id: page_id(10),
            inbound_links: 0,
            entry_point: false,
        },
        PageState {
            id: page_id(11),
            inbound_links: 2,
            entry_point: false,
        },
        PageState {
            id: page_id(12),
            inbound_links: 0,
            entry_point: true,
        },
    ];
    let decisions = run(&[], &pages, 1);
    assert_eq!(
        decisions,
        vec![Decision {
            subject: Subject::Page(page_id(10)),
            finding: Finding::UnlinkedPage,
            state: VisibleState::Unlinked,
        }]
    );
}

#[test]
fn a_claim_without_verified_support_is_flagged_as_unsupported() {
    let bare = claim(1, ClaimType::Definition, 1);
    let decisions = run(
        &[ClaimState {
            supports: 0,
            ..state(&bare)
        }],
        &[],
        10,
    );
    assert_eq!(
        decisions,
        vec![Decision {
            subject: Subject::Claim(claim_id(1)),
            finding: Finding::Unsupported,
            state: VisibleState::Unsupported,
        }]
    );
}

#[test]
fn a_proposed_claim_is_not_yet_expected_to_have_support() {
    let mut proposed = claim(1, ClaimType::Definition, 1);
    proposed.status = ClaimStatus::Proposed;
    assert!(run(
        &[ClaimState {
            supports: 0,
            ..state(&proposed)
        }],
        &[],
        10
    )
    .is_empty());
}

// Properties of the decisions

fn mixed() -> (Vec<Claim>, Vec<PageState>) {
    let claims = vec![
        claim(1, ClaimType::MeasuredValue, 0),
        claim(2, ClaimType::Definition, 5),
        claim(3, ClaimType::Definition, 6),
        claim(4, ClaimType::Formula, 7),
    ];
    let pages = vec![
        PageState {
            id: page_id(20),
            inbound_links: 0,
            entry_point: false,
        },
        PageState {
            id: page_id(21),
            inbound_links: 0,
            entry_point: false,
        },
    ];
    (claims, pages)
}

fn states<'a>(claims: &'a [Claim]) -> Vec<ClaimState<'a>> {
    claims
        .iter()
        .map(|c| match c.id {
            id if id == claim_id(2) || id == claim_id(3) => keyed(c, "same"),
            id if id == claim_id(4) => ClaimState {
                supports: 0,
                ..state(c)
            },
            _ => state(c),
        })
        .collect()
}

#[test]
fn the_decisions_do_not_depend_on_the_input_order() {
    let (claims, pages) = mixed();
    let forward = run(&states(&claims), &pages, 10_000);
    let mut reversed_states = states(&claims);
    reversed_states.reverse();
    let mut reversed_pages = pages.clone();
    reversed_pages.reverse();
    let backward = run(&reversed_states, &reversed_pages, 10_000);
    assert_eq!(forward, backward);
    assert_eq!(forward.len(), 5, "{forward:?}");
    let mut sorted = forward.clone();
    sorted.sort();
    assert_eq!(forward, sorted, "decisions come in a fixed order");
}

#[test]
fn every_decision_has_its_own_visible_state() {
    let (claims, pages) = mixed();
    let decisions = run(&states(&claims), &pages, 10_000);
    let mut labels = std::collections::BTreeSet::new();
    for decision in &decisions {
        assert!(!decision.state.label().is_empty());
        labels.insert(decision.state.label());
    }
    assert_eq!(
        labels.len(),
        4,
        "recheck, duplicate, unlinked and unsupported are told apart"
    );
}

#[test]
fn one_claim_can_carry_several_findings() {
    let old = claim(1, ClaimType::MeasuredValue, 0);
    let decisions = run(
        &[ClaimState {
            supports: 0,
            ..state(&old)
        }],
        &[],
        10_000,
    );
    let findings: Vec<_> = decisions.iter().map(|d| d.finding).collect();
    assert_eq!(findings.len(), 2);
    assert!(findings.contains(&Finding::Unsupported));
    assert!(findings
        .iter()
        .any(|f| matches!(f, Finding::Expired { .. })));
}
