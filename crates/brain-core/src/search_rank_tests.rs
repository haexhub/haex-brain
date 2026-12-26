use super::*;
use crate::credibility::Level;
use crate::ids::ClaimId;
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
    }
}

fn order(candidates: &[Candidate]) -> Vec<u128> {
    order_disputed(candidates, &[])
}

fn order_disputed(candidates: &[Candidate], disputes: &[[u128; 2]]) -> Vec<u128> {
    let disputes: Vec<[ClaimId; 2]> = disputes.iter().map(|pair| pair.map(id)).collect();
    rank(candidates, &disputes)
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

/// Claims 1, 2, 3, … from the most to the least relevant.
fn falling(count: u32) -> Vec<Candidate> {
    (1..=count)
        .map(|n| hit(n.into(), 100 - n, Level::Low, false))
        .collect()
}

#[test]
fn the_sides_of_a_disagreement_stay_together_at_the_place_of_the_best_one() {
    assert_eq!(order_disputed(&falling(5), &[[2, 4]]), vec![1, 2, 4, 3, 5]);
    assert_eq!(order_disputed(&falling(5), &[[4, 2]]), vec![1, 2, 4, 3, 5]);
}

#[test]
fn two_disagreements_do_not_interleave() {
    let disputes = [[2, 4], [1, 3]];
    assert_eq!(order_disputed(&falling(4), &disputes), vec![1, 3, 2, 4]);
}

#[test]
fn a_claim_in_several_disagreements_keeps_all_their_sides_together() {
    // 5 disagrees with 2 and with 6, and 6 with 4.
    let mut disputes = [[2, 5], [5, 6], [4, 6]];
    let mut hits = falling(7);
    for _ in 0..hits.len() {
        hits.rotate_left(1);
        disputes.rotate_left(1);
        assert_eq!(order_disputed(&hits, &disputes), vec![1, 2, 4, 5, 6, 3, 7]);
    }
}

#[test]
fn a_disagreement_with_a_claim_that_is_no_candidate_adds_nothing() {
    assert_eq!(order_disputed(&falling(3), &[[3, 9]]), vec![1, 2, 3]);
}

#[test]
fn nothing_ranks_to_nothing() {
    assert!(rank(&[], &[[id(1), id(2)]]).is_empty());
}
