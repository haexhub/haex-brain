//! Disagreements and viewpoints through the facade (T080, T082, FR-014 to FR-017, FR-054, FR-055,
//! FR-059, FR-060).

mod common;

use brain_core::actor::{AccessLevel, Actor};
use brain_core::claim::{Claim, ClaimStatus, EvidenceStatus};
use brain_core::conflict::{Decision, Disagreement, Finding, Status};
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, PageId};
use brain_core::intake::{Check, Content, Stage};
use brain_kb::decide::{decide, dismiss};
use brain_kb::json::{disagreements_json, finding_json, proposal_json, viewpoints_json};
use brain_kb::propose::{propose, ProposalOutcome};
use brain_kb::ratings::rate_source;
use brain_kb::read::{all_disagreements, disagreements, held_by, viewpoints, where_from};
use brain_kb::{upkeep, KbError};
use brain_store::db::Transactions;
use brain_store::wiki_repo;
use common::*;

fn found(outcome: &ProposalOutcome) -> &Disagreement {
    match outcome.findings.as_slice() {
        [Finding::Disagreement(found)] => found,
        other => panic!("one disagreement: {other:?} ({:?})", outcome.rejection),
    }
}

fn stored(test: &TestDb, id: ClaimId) -> Claim {
    test.read(|db| wiki_repo::claim(db, id)).unwrap()
}

fn standing(test: &TestDb, id: ClaimId) -> (ClaimStatus, Option<EvidenceStatus>) {
    let claim = stored(test, id);
    (claim.status, claim.evidence_status)
}

const CONTESTED: (ClaimStatus, Option<EvidenceStatus>) =
    (ClaimStatus::Disagreeing, Some(EvidenceStatus::Contested));
const SINGLE: (ClaimStatus, Option<EvidenceStatus>) =
    (ClaimStatus::Integrated, Some(EvidenceStatus::SingleSource));

/// The pendulum's mass as 0.5 kg and as 0.7 kg.
fn disputed(test: &TestDb, world: &World) -> (ClaimId, ClaimId, Disagreement) {
    let page = seed(test);
    let first = integrate(test, world, pendulum(page));
    let other = weighed(world, page, "notes/zweite.txt", "0,70", 0.7);
    let outcome = propose(test, &world.env(), &Actor::User, other).unwrap();
    assert_eq!(outcome.checks.contradiction, Check::Raised);
    (first, new_claim(&outcome), found(&outcome).clone())
}

#[test]
fn both_contradicting_claims_stay_and_are_listed_side_by_side_with_their_sources() {
    let (test, world) = (test_db(), World::new());
    let (first, second, dispute) = disputed(&test, &world);
    assert_eq!(standing(&test, first), CONTESTED);
    assert_eq!(standing(&test, second), CONTESTED);
    let listed = test
        .read(|db| disagreements(db, &world.env(), &Actor::User, None))
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].disagreement, dispute);
    assert_eq!(
        listed[0].claims.each_ref().map(|c| c.claim.id),
        dispute.claims
    );
    for view in &listed[0].claims {
        assert_eq!(
            only_origin(view).quote.text.contains("0,50"),
            view.claim.id == first
        );
    }
    let json = disagreements_json(&listed);
    assert_eq!(json["disagreements"][0]["status"], "open");
    assert_eq!(json["disagreements"][0]["certainty"], "confirmed");
    assert_eq!(
        json["disagreements"][0]["claims"][1]["evidence_status"],
        "contested"
    );
}

#[test]
fn disagreements_are_listed_by_expert_and_only_with_the_read_level() {
    let (test, world) = (test_db(), World::new());
    disputed(&test, &world);
    let list = |actor: &Actor, expert| {
        test.read(|db| disagreements(db, &world.env(), actor, expert))
            .map(|found| found.len())
    };
    assert_eq!(list(&Actor::User, Some("Physik")).unwrap(), 1);
    assert!(list(&Actor::User, Some("Chemie")).is_err());
    let reader = Actor::agent("helfer", AccessLevel::Read).unwrap();
    assert_eq!(list(&reader, None).unwrap(), 1);
    let off = Actor::agent("helfer", AccessLevel::Off).unwrap();
    assert!(matches!(list(&off, None), Err(KbError::NotAllowed { .. })));
}

#[test]
fn an_agents_contradicting_proposal_reports_the_conflict_but_changes_no_claim() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let first = integrate(&test, &world, pendulum(page));
    let other = weighed(&world, page, "notes/zweite.txt", "0,70", 0.7);
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    let outcome = propose(&test, &world.env(), &agent, other).unwrap();
    assert_eq!(outcome.stage, Stage::Checked);
    found(&outcome);
    assert_eq!(standing(&test, first), SINGLE);
    assert_eq!(count(&test, "SELECT count(*) FROM disagreement"), 0);
    let checks: String = test.one(
        "SELECT check_results FROM proposal WHERE actor_kind = 'agent'",
        &[],
    );
    assert!(checks.contains(r#""contradiction":"raised""#), "{checks}");
    assert!(checks.contains(&first.to_string()), "{checks}");
}

#[test]
fn the_users_decision_is_kept_and_returns_both_claims_unchanged() {
    let (test, world) = (test_db(), World::new());
    let (first, second, dispute) = disputed(&test, &world);
    let content = |id| {
        test.read(|db| wiki_repo::revisions(db, id))
            .map(|r| format!("{r:?}"))
            .unwrap()
    };
    let before = [content(first), content(second)];
    let settled = test
        .write(|tx| {
            let trust = Decision::Trust(first);
            decide(
                tx,
                &world.env(),
                &Actor::User,
                dispute.id,
                trust,
                "nachgewogen",
            )
        })
        .unwrap();
    assert!(
        matches!(settled.status, Status::Decided { ref reason, at, .. }
        if reason == "nachgewogen" && at == world.clock_now())
    );
    assert_eq!(standing(&test, first), SINGLE);
    assert_eq!(standing(&test, second), SINGLE);
    assert_eq!([content(first), content(second)], before);
    assert!(test
        .read(|db| disagreements(db, &world.env(), &Actor::User, None))
        .unwrap()
        .is_empty());
}

#[test]
fn only_the_user_settles_a_disagreement() {
    let (test, world) = (test_db(), World::new());
    let (first, _, dispute) = disputed(&test, &world);
    let assistant = Actor::Assistant {
        model_identity_id: brain_core::ids::ModelIdentityId::from_uuid(uuid::Uuid::from_u128(7)),
    };
    let agent = Actor::agent("helfer", AccessLevel::ReadPropose).unwrap();
    for actor in [assistant, agent] {
        let refused = test.write(|tx| dismiss(tx, &world.env(), &actor, dispute.id));
        assert!(matches!(refused, Err(KbError::NotAllowed { .. })));
    }
    assert_eq!(standing(&test, first), CONTESTED);
}

#[test]
fn a_claim_in_two_disagreements_stays_disagreeing_until_both_are_settled() {
    let (test, world) = (test_db(), World::new());
    let (first, second, dispute) = disputed(&test, &world);
    let page = stored(&test, first).page_id;
    let third = weighed(&world, page, "notes/dritte.txt", "0,90", 0.9);
    let outcome = propose(&test, &world.env(), &Actor::User, third).unwrap();
    assert_eq!(outcome.findings.len(), 2);
    test.write(|tx| dismiss(tx, &world.env(), &Actor::User, dispute.id))
        .unwrap();
    assert_eq!(standing(&test, first), CONTESTED);
    for finding in &outcome.findings {
        let Finding::Disagreement(other) = finding else {
            panic!("{finding:?}");
        };
        test.write(|tx| dismiss(tx, &world.env(), &Actor::User, other.id))
            .unwrap();
    }
    for claim in [first, second, new_claim(&outcome)] {
        assert_eq!(standing(&test, claim), SINGLE);
    }
}

#[test]
fn a_fact_is_corroborated_once_two_independent_sources_are_credible() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let claim = integrate(&test, &world, pendulum(page));
    integrate_support(&test, &world, page);
    assert_eq!(standing(&test, claim), SINGLE, "nobody rated the sources");
    let view = || {
        test.read(|db| where_from(db, &world.env(), &Actor::User, claim))
            .unwrap()
    };
    for origin in view().origins() {
        test.write(|tx| {
            let level = Level::High;
            let reasons = ["Lehrbuch".to_owned()];
            rate_source(
                tx,
                &world.env(),
                &Actor::User,
                origin.source.id,
                level,
                &reasons,
            )
        })
        .unwrap();
    }
    let corroborated = Some(EvidenceStatus::Corroborated);
    assert_eq!(
        view().claim.evidence_status,
        corroborated,
        "at once when read"
    );
    test.write(|tx| upkeep::run(tx, &world.env())).unwrap();
    assert_eq!(stored(&test, claim).evidence_status, corroborated);
}

fn integrate_support(test: &TestDb, world: &World, page: PageId) {
    let repeat = weighed(world, page, "notes/zweite.txt", "0,50", 0.5);
    let outcome = propose(test, &world.env(), &Actor::User, repeat).unwrap();
    assert!(outcome.findings.is_empty());
    assert_eq!(outcome.checks.contradiction, Check::NotApplicable);
}

#[test]
fn differing_opinions_are_shown_together_and_never_as_a_disagreement() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    integrate(&test, &world, pendulum(page));
    let opinions = [
        ("notes/b.txt", "Zoe", "Pendeluhren gehen genau genug."),
        ("notes/a.txt", "anna", "Diese Zeitmesser taugen nichts."),
    ];
    for (locator, holder, text) in opinions {
        let input = opinion(&world, page, locator, holder, text);
        let outcome = propose(&test, &world.env(), &Actor::User, input).unwrap();
        assert_eq!(outcome.findings, [], "{:?}", outcome.rejection);
        assert_eq!(
            outcome.stage,
            Stage::Integrated,
            "{:?}",
            outcome.not_integrated
        );
    }
    let ask = |question: &str| {
        test.read(|db| viewpoints(db, &world.env(), &Actor::User, question))
            .unwrap()
    };
    let overviews = ask("Gehen Pendeluhren genau?");
    assert_eq!(overviews.len(), 1);
    assert_eq!(overviews[0].page.id, page);
    let holders: Vec<_> = overviews[0]
        .positions
        .iter()
        .map(|view| held_by(view).unwrap().holder.as_str())
        .collect();
    assert_eq!(
        holders,
        ["anna", "Zoe"],
        "both, by holder, without the fact"
    );
    let json = viewpoints_json("Gehen Pendeluhren genau?", &overviews);
    assert_eq!(json["ranked"], false);
    let first = &json["viewpoints"][0]["positions"][0];
    assert_eq!(first["held_by"]["holder"], "anna");
    assert_eq!(first["claim"]["quotes"].as_array().unwrap().len(), 1);
    assert!(ask("Quantenfeldtheorie").is_empty());
}

#[test]
fn the_users_own_position_is_shown_with_the_viewpoints_of_its_page() {
    let (test, world) = (test_db(), World::new());
    let (first, _, dispute) = disputed(&test, &world);
    let page = stored(&test, first).page_id;
    let text = "Pendeluhren gehen genau genug.";
    integrate(
        &test,
        &world,
        opinion(&world, page, "notes/b.txt", "Zoe", text),
    );
    test.write(|tx| {
        let own = Decision::OwnPosition("Die Waage war falsch.".into());
        decide(tx, &world.env(), &Actor::User, dispute.id, own, "geprüft")
    })
    .unwrap();
    let overviews = test
        .read(|db| viewpoints(db, &world.env(), &Actor::User, "Pendeluhren"))
        .unwrap();
    let own = &overviews[0].own_positions;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].text, "Die Waage war falsch.");
    assert_eq!(own[0].about, dispute.claims);
    let json = viewpoints_json("Pendeluhren", &overviews);
    assert_eq!(json["viewpoints"][0]["own_positions"][0]["holder"], "user");
}

#[test]
fn a_finding_names_both_claims_in_json() {
    let (test, world) = (test_db(), World::new());
    let (_, _, dispute) = disputed(&test, &world);
    let json = finding_json(&Finding::Disagreement(dispute.clone()));
    assert_eq!(json["kind"], "disagreement");
    assert_eq!(json["disagreement"]["id"], dispute.id.to_string());
    assert_eq!(json["disagreement"]["reason"], "different_values");
    assert_eq!(json["disagreement"]["decision"], serde_json::Value::Null);
}

#[test]
fn a_retired_position_the_index_still_holds_opens_no_overview() {
    let (test, world) = (test_db(), World::new());
    let page = seed(&test);
    let text = "Pendeluhren gehen genau genug.";
    let claim = integrate(
        &test,
        &world,
        opinion(&world, page, "notes/b.txt", "Zoe", text),
    );
    test.write(|tx| wiki_repo::set_claim_status(tx, claim, ClaimStatus::Retired))
        .unwrap();
    let overviews = test
        .read(|db| viewpoints(db, &world.env(), &Actor::User, "Pendeluhren"))
        .unwrap();
    assert!(overviews.is_empty(), "{overviews:?}");
}

/// Two contradicting claims whose disagreement nobody recorded, as from before the check existed.
fn unchecked(test: &TestDb, world: &World) -> (ClaimId, ClaimId) {
    let page = seed(test);
    let first = integrate(test, world, pendulum(page));
    let second = integrate(test, world, length(page));
    revise_to_mass(test, second, 0.7);
    (first, second)
}

fn revise_to_mass(test: &TestDb, claim: ClaimId, kg: f64) {
    let parent = test
        .read(|db| wiki_repo::current_revision(db, claim))
        .unwrap()
        .unwrap()
        .id;
    test.write(|tx| {
        wiki_repo::append_revision(
            tx,
            vocabulary().units(),
            &wiki_repo::NewRevision {
                id: uuid::Uuid::new_v4(),
                claim_id: claim,
                parent: Some(parent),
                content: &Content::Structured(mass(kg)),
                position: None,
                author: wiki_repo::Author::User,
                reason: "Korrektur",
                at: brain_core::ports::Timestamp::from_unix_seconds(START + 1),
            },
        )
    })
    .unwrap();
}

#[test]
fn upkeep_finds_a_contradiction_no_intake_saw_and_raises_it_once() {
    let (test, world) = (test_db(), World::new());
    let (first, second) = unchecked(&test, &world);
    assert_eq!(standing(&test, first), SINGLE);
    let run = || test.write(|tx| upkeep::run(tx, &world.env())).unwrap();
    run();
    assert_eq!(standing(&test, first), CONTESTED);
    assert_eq!(standing(&test, second), CONTESTED);
    let open = || {
        test.read(|db| disagreements(db, &world.env(), &Actor::User, None))
            .unwrap()
    };
    let id = open()[0].disagreement.id;
    run();
    assert_eq!(open().len(), 1);

    test.write(|tx| dismiss(tx, &world.env(), &Actor::User, id))
        .unwrap();
    run();
    assert!(open().is_empty(), "a dismissed one does not come back");
    assert_eq!(standing(&test, first), SINGLE);
}

#[test]
fn a_failed_upkeep_is_reported_and_does_not_hide_that_the_proposal_was_recorded() {
    let (test, world) = (test_db(), World::new());
    let (first, second, _) = disputed(&test, &world);
    let page = stored(&test, first).page_id;
    let mut pair = [first, second].map(|id| id.to_string());
    pair.sort();
    test.execute(
        "INSERT INTO disagreement (id, claim_a, claim_b, reason, certainty, detector, detected_at)
         VALUES ('no uuid', ?1, ?2, 'unclear', 'possible', 'structured_rule', ?3)",
        &[&pair[0], &pair[1], &"2027-01-15T08:00:00Z"],
    )
    .unwrap();
    let outcome = propose(&test, &world.env(), &Actor::User, cart(&world, page)).unwrap();
    assert_eq!(outcome.stage, Stage::Integrated);
    let reason = outcome.upkeep_failed.as_deref().unwrap();
    assert!(reason.contains("disagreement id"), "{reason}");
    let claim = new_claim(&outcome);
    assert_eq!(standing(&test, claim), SINGLE, "it is stored");
    assert_eq!(proposal_json(&outcome, None)["upkeep_failed"], reason);
}

/// Later insights can make a decision wrong. The clock of the test stands still, so every
/// correction must still count.
#[test]
fn the_user_corrects_a_decision_and_the_earlier_ones_stay_on_record() {
    let (test, world) = (test_db(), World::new());
    let (first, _, dispute) = disputed(&test, &world);
    // Own positions show only on a page that has a position, and after its last correction.
    let page = stored(&test, first).page_id;
    let held = "Pendeluhren gehen genau genug.";
    integrate(
        &test,
        &world,
        opinion(&world, page, "notes/b.txt", "Zoe", held),
    );
    let settle = |decision, reason| {
        test.write(|tx| decide(tx, &world.env(), &Actor::User, dispute.id, decision, reason))
            .unwrap()
    };
    let own = || {
        let shown = test
            .read(|db| viewpoints(db, &world.env(), &Actor::User, "Pendeluhren"))
            .unwrap();
        let all = shown.iter().flat_map(|overview| &overview.own_positions);
        all.map(|position| position.text.clone())
            .collect::<Vec<_>>()
    };
    settle(Decision::OwnPosition("etwa 0,6 kg".into()), "geschätzt");
    assert_eq!(own(), ["etwa 0,6 kg"]);
    settle(Decision::Trust(first), "nachgewogen");

    assert_eq!(own(), Vec::<String>::new(), "the estimate no longer holds");
    let listed = test
        .read(|db| all_disagreements(db, &world.env(), &Actor::User, None))
        .unwrap();
    let json = disagreements_json(&listed);
    let shown = &json["disagreements"][0];
    assert_eq!(shown["decision_reason"], "nachgewogen", "{shown}");
    assert_eq!(shown["replaced"][0]["decision_reason"], "geschätzt");
    assert_eq!(shown["replaced"][0]["decision"]["text"], "etwa 0,6 kg");

    let dismissed = test
        .write(|tx| dismiss(tx, &world.env(), &Actor::User, dispute.id))
        .unwrap();
    let listed = test
        .read(|db| all_disagreements(db, &world.env(), &Actor::User, None))
        .unwrap();
    assert_eq!(listed[0].disagreement.status, dismissed.status);
    assert_eq!(listed[0].replaced.len(), 2);
    let open = test
        .read(|db| disagreements(db, &world.env(), &Actor::User, None))
        .unwrap();
    assert!(open.is_empty(), "a correction does not reopen it");

    let reader = Actor::agent("helfer", AccessLevel::Read).unwrap();
    let refused = test.read(|db| all_disagreements(db, &world.env(), &reader, None));
    assert!(
        matches!(refused, Err(KbError::NotAllowed { .. })),
        "the user's reasons are not for other agents"
    );
}
