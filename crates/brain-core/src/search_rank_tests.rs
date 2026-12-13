use super::*;
use crate::credibility::Level;
use crate::ids::{ClaimId, DisagreementId};
use uuid::Uuid;

fn id(n: u128) -> ClaimId {
    ClaimId::from_uuid(Uuid::from_u128(n))
}

fn hit(n: u128, relevance: u32, credibility: Level, expired: bool) -> Candidate {
    Candidate {
        claim: id(n),
        relevance,
        credibility,
        expired,
        disagreement: None,
    }
}

fn order(candidates: &[Candidate]) -> Vec<u128> {
    rank(candidates)
        .iter()
        .map(|c| c.as_uuid().as_u128())
        .collect()
}

#[test]
fn relevance_comes_first() {
    let hits = [
        hit(1, 10, Level::High, false),
        hit(2, 90, Level::Low, true),
        hit(3, 50, Level::Medium, false),
    ];
    assert_eq!(order(&hits), vec![2, 3, 1]);
}

#[test]
fn equal_relevance_is_decided_by_credibility_then_freshness() {
    let hits = [
        hit(1, 5, Level::Low, false),
        hit(2, 5, Level::High, true),
        hit(3, 5, Level::High, false),
        hit(4, 5, Level::Unrated, false),
    ];
    assert_eq!(order(&hits), vec![3, 2, 1, 4]);
}

#[test]
fn an_unrated_claim_ranks_below_a_low_one() {
    let hits = [
        hit(1, 5, Level::Unrated, false),
        hit(2, 5, Level::Low, false),
    ];
    assert_eq!(order(&hits), vec![2, 1]);
}

#[test]
fn full_ties_fall_back_to_the_id() {
    let hits = [
        hit(9, 5, Level::Low, false),
        hit(3, 5, Level::Low, false),
        hit(6, 5, Level::Low, false),
    ];
    assert_eq!(order(&hits), vec![3, 6, 9]);
}

#[test]
fn identical_inputs_give_the_identical_order_in_any_arrival_order() {
    let hits = [
        hit(1, 5, Level::Low, false),
        hit(2, 5, Level::Low, true),
        hit(3, 7, Level::Unrated, false),
        hit(4, 5, Level::High, false),
        hit(5, 7, Level::Unrated, false),
        hit(6, 1, Level::High, false),
    ];
    let expected = order(&hits);
    let mut permuted = hits.to_vec();
    for round in 0..hits.len() {
        permuted.rotate_left(1);
        assert_eq!(order(&permuted), expected, "rotation {round}");
        permuted.reverse();
        assert_eq!(order(&permuted), expected, "reversed rotation {round}");
    }
    assert_eq!(order(&hits), order(&hits));
}

#[test]
fn a_claim_listed_twice_appears_once() {
    let hits = [hit(1, 5, Level::Low, false), hit(1, 5, Level::Low, false)];
    assert_eq!(order(&hits), vec![1]);
    let differing = [
        hit(1, 5, Level::Low, false),
        hit(2, 6, Level::Low, false),
        hit(1, 9, Level::Low, false),
    ];
    assert_eq!(order(&differing), vec![1, 2], "the better entry decides");
}

#[test]
fn the_sides_of_a_disagreement_stay_together_at_the_place_of_the_best_one() {
    let dispute = DisagreementId::from_uuid(Uuid::from_u128(77));
    let side = |n, relevance| Candidate {
        disagreement: Some(dispute),
        ..hit(n, relevance, Level::Medium, false)
    };
    let hits = [
        hit(1, 90, Level::Low, false),
        side(2, 80),
        hit(3, 70, Level::Low, false),
        side(4, 10),
        hit(5, 5, Level::Low, false),
    ];
    assert_eq!(order(&hits), vec![1, 2, 4, 3, 5]);
}

#[test]
fn two_disagreements_do_not_interleave() {
    let a = DisagreementId::from_uuid(Uuid::from_u128(1));
    let b = DisagreementId::from_uuid(Uuid::from_u128(2));
    let in_group = |n, relevance, group| Candidate {
        disagreement: Some(group),
        ..hit(n, relevance, Level::Low, false)
    };
    let hits = [
        in_group(1, 90, a),
        in_group(2, 80, b),
        in_group(3, 70, a),
        in_group(4, 60, b),
    ];
    assert_eq!(order(&hits), vec![1, 3, 2, 4]);
}

#[test]
fn nothing_ranks_to_nothing() {
    assert!(rank(&[]).is_empty());
}

#[test]
fn duplicate_entries_with_equal_keys_give_the_same_order_whatever_their_arrival() {
    let dispute = DisagreementId::from_uuid(Uuid::from_u128(900));
    let plain = hit(1, 90, Level::High, false);
    let disputed = Candidate {
        disagreement: Some(dispute),
        ..plain
    };
    let second = hit(2, 80, Level::High, false);
    let third = Candidate {
        disagreement: Some(dispute),
        ..hit(3, 10, Level::High, false)
    };
    let forward = order(&[plain, disputed, second, third]);
    let backward = order(&[disputed, plain, third, second]);
    let mixed = order(&[third, plain, second, disputed]);
    assert_eq!(forward, backward);
    assert_eq!(forward, mixed);
    assert_eq!(
        forward,
        vec![1, 3, 2],
        "a known disagreement is kept together"
    );
}
