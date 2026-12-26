//! An intake is replayed from what was recorded, without source and model (T086, SC-014, FR-043,
//! FR-061).

mod lab;

use brain_core::actor::Actor;
use brain_core::claim::FactRelease;
use brain_core::conflict::{Finding, Reason, Status};
use brain_core::ids::ClaimId;
use brain_core::intake::{Content, Stage};
use brain_kb::decide::dismiss;
use brain_kb::propose::{propose, ProposalOutcome};
use brain_kb::KbError;
use brain_run::error::{RunError, RunResult};
use brain_run::intake_replay::{replay_intake, Conflict, IntakeReplay, Replayed, Said};
use brain_run::intake_runner::IntakeOutcome;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{QuoteRef, Recorded};
use brain_store::StoreError;
use lab::common::*;
use lab::*;
use uuid::Uuid;

const TEXT: &str = "Das Pendel wiegt ein halbes Kilo.";

fn replayed(lab: &Lab, proposal: Uuid) -> RunResult<IntakeReplay> {
    lab.test
        .read(|db| Ok::<_, StoreError>(replay_intake(db, &Actor::User, proposal)))
        .unwrap()
}

/// The replay of `outcome`, which must show the same decision and the same quotes of the claim.
fn same(lab: &Lab, outcome: &ProposalOutcome) -> IntakeReplay {
    let replay = replayed(lab, outcome.proposal_id).unwrap();
    let proposal = &replay.intake.proposal;
    assert_eq!(proposal.stage, outcome.stage);
    assert_eq!(replay.intake.recorded.as_ref(), Some(&outcome.recorded));
    assert_eq!(proposal.rejection_reason, outcome.rejection);
    assert_eq!(replay.not_integrated, outcome.not_integrated);
    for (name, check) in [
        ("source", outcome.checks.source),
        ("quote", outcome.checks.quote),
        ("validation", outcome.checks.validation),
        ("duplicate", outcome.checks.duplicate),
        ("frame", outcome.checks.frame),
        ("contradiction", outcome.checks.contradiction),
    ] {
        assert_eq!(proposal.check_results[name], check.as_str(), "{name}");
    }
    let found: Vec<_> = outcome
        .findings
        .iter()
        .filter_map(|finding| match finding {
            Finding::Disagreement(found) => Some(found.clone()),
            Finding::Scoped(_) => None,
        })
        .collect();
    assert_eq!(replay.changes.disagreements, found);
    let quotes: Vec<_> = replay
        .changes
        .quotes
        .iter()
        .map(|quote| match quote {
            QuoteRef::Present(quote) => quote.id,
            QuoteRef::Removed(marker) => panic!("{marker:?}"),
        })
        .collect();
    let expected = match outcome.recorded {
        Recorded::Rejected | Recorded::Pending => &[][..],
        _ => &outcome.quotes,
    };
    assert_eq!(quotes, expected);
    replay
}

/// A text a model read into structure, and the mass of free text it suspects to differ.
fn with_models(lab: &Lab) -> IntakeOutcome {
    integrate(
        &lab.test,
        &lab.world,
        lab.text("Das Pendel wiegt zwei Kilo."),
    );
    lab.propose(&Actor::User, lab.text(TEXT), &[MASS, CONFLICT])
        .unwrap()
}

fn said(replay: &IntakeReplay) -> Vec<Said> {
    replay
        .outputs
        .iter()
        .map(|output| match output {
            Replayed::Present(output) => output.said.clone(),
            Replayed::Removed(marker) => panic!("{marker:?}"),
        })
        .collect()
}

#[test]
fn a_replay_shows_the_proposal_the_outputs_and_the_changes_and_makes_none() {
    let lab = Lab::new();
    let outcome = with_models(&lab);
    let rows = |lab: &Lab| {
        [
            "proposal",
            "claim_revision",
            "quote",
            "quote_check",
            "model_record",
        ]
        .map(|table| lab.test.rows(table))
    };
    let before = rows(&lab);
    let (asked, fetched) = (lab.model.requests().len(), lab.world.fetch.calls().len());

    let replay = same(&lab, &outcome.proposal);

    assert_eq!(rows(&lab), before);
    assert_eq!(lab.model.requests().len(), asked);
    assert_eq!(lab.world.fetch.calls().len(), fetched);
    assert_eq!(replay.intake.read_from.as_deref(), Some(TEXT));
    assert_eq!(replay.intake.model_records, outcome.records);
    assert_eq!(
        said(&replay),
        [
            Said::Structure(Some(mass(0.5))),
            Said::Conflicts(vec![Conflict {
                number: 1,
                explanation: "Zwei Massen.".into()
            }])
        ]
    );
    let draft = replay.intake.draft.as_ref().unwrap();
    assert_eq!(draft.content, Content::Structured(mass(0.5)));
    assert_eq!(draft.quotes[0].text, QUOTE);
    let revision = replay.changes.revision.as_ref().unwrap();
    assert_eq!(revision.content, draft.content);
    let [Replayed::Present(source)] = &replay.sources[..] else {
        panic!("one source: {:?}", replay.sources);
    };
    assert_eq!(source.extraction.id, draft.quotes[0].source_extraction);
    assert_eq!(source.version.id, draft.quotes[0].source_version);
}

#[test]
fn what_happened_since_changes_nothing_in_a_replay() {
    let lab = Lab::new();
    let outcome = with_models(&lab).proposal;
    let before = same(&lab, &outcome);
    let claim = new_claim(&outcome);
    lab.world.advance_days(3);
    lab.world.serve(LOCATOR, "Etwas anderes.");
    lab.correct(claim);
    let found = before.changes.disagreements[0].id;
    lab.test
        .write(|tx| dismiss(tx, &lab.world.env(), &Actor::User, found))
        .unwrap();
    let after = same(&lab, &outcome);
    assert_eq!(after, before);
    assert_eq!(after.changes.disagreements[0].status, Status::Open);
}

#[test]
fn every_kind_of_decision_is_replayed() {
    let lab = Lab::new();
    let env = lab.world.env();
    let run = |actor: &Actor, input| propose(&lab.test, &env, actor, input).unwrap();

    let new = run(&Actor::User, pendulum(lab.page));
    assert!(same(&lab, &new).changes.revision.is_some());

    let again = weighed(&lab.world, lab.page, "notes/b.txt", "0,50", 0.5);
    let attached = run(&Actor::User, again);
    assert!(matches!(
        attached.recorded,
        Recorded::AttachedSupport { .. }
    ));
    assert_eq!(same(&lab, &attached).changes.revision, None);

    let mut wrong = pendulum(lab.page);
    wrong.quotes[0].text = "Das steht dort nicht.".into();
    let rejected = run(&Actor::User, wrong);
    assert_eq!(rejected.stage, Stage::Rejected);
    same(&lab, &rejected);

    let waiting = run(&agent(), cart(&lab.world, lab.page));
    assert_eq!(waiting.stage, Stage::Checked);
    same(&lab, &waiting);

    let mut held_by_nobody = lab.text(TEXT);
    held_by_nobody.position = None;
    let waiting = run(&Actor::User, held_by_nobody);
    assert!(waiting.not_integrated.is_some());
    same(&lab, &waiting);

    let text = run(&Actor::User, lab.text(TEXT));
    same(&lab, &text);
    let mut release = lab.text(TEXT);
    release.release = FactRelease::UserReleased;
    let released = run(&Actor::User, release);
    assert!(matches!(
        released.recorded,
        Recorded::ReleasedExisting { .. }
    ));
    same(&lab, &released);

    as_recorded_before(&lab);
    for outcome in [new, attached, rejected, released] {
        same(&lab, &outcome);
    }
}

#[test]
fn an_answer_that_was_left_out_is_replayed_as_unusable() {
    for (answer, expected) in [
        ("null", Said::Structure(None)),
        ("Das kann ich nicht.", Said::Unusable),
    ] {
        let lab = Lab::new();
        let outcome = lab
            .propose(&Actor::User, lab.text(TEXT), &[answer])
            .unwrap();
        let replay = same(&lab, &outcome.proposal);
        assert_eq!(said(&replay), [expected]);
        assert_eq!(replay.intake.read_from, None);
    }
}

#[test]
fn removed_content_reads_removed_in_the_next_replay() {
    let lab = Lab::new();
    let outcome = with_models(&lab).proposal;
    same(&lab, &outcome);
    let version: String = lab.test.one("SELECT id FROM source_version", &[]);
    lab.remove(version.parse().unwrap());
    all_removed(&lab, &outcome);
}

/// The rows came from another device after the removal, which was not applied to them yet.
#[test]
fn content_that_arrives_behind_its_removal_reads_removed_too() {
    let lab = Lab::new();
    let outcome = with_models(&lab).proposal;
    lab.test
        .write(|tx| {
            tx.execute(
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 SELECT id, 'source_version', retrieved_at, 'asked' FROM source_version",
                &[],
            )
            .map_err(StoreError::from)
        })
        .unwrap();
    all_removed(&lab, &outcome);
}

fn all_removed(lab: &Lab, outcome: &ProposalOutcome) {
    let replay = replayed(lab, outcome.proposal_id).unwrap();
    assert_eq!(replay.intake.draft, None);
    assert_eq!(replay.intake.read_from, None);
    assert_eq!(replay.intake.recorded.as_ref(), Some(&outcome.recorded));
    let revision = replay.changes.revision.unwrap();
    assert_eq!(revision.content, Content::Structured(mass(0.5)), "it stays");
    let [found] = &replay.changes.disagreements[..] else {
        panic!("one disagreement: {:?}", replay.changes.disagreements);
    };
    assert!(
        matches!(&found.reason, Reason::Suggested { explanation, .. } if explanation.is_empty()),
        "{found:?}"
    );
    assert_eq!(replay.outputs.len(), 2);
    let is_removed = |removed: bool| assert!(removed);
    for output in &replay.outputs {
        is_removed(matches!(output, Replayed::Removed(_)));
    }
    is_removed(matches!(replay.sources[..], [Replayed::Removed(_)]));
    is_removed(matches!(replay.changes.quotes[..], [QuoteRef::Removed(_)]));
}

#[test]
fn an_output_that_does_not_give_the_recorded_claim_is_an_error() {
    let lab = Lab::new();
    let first = lab.propose(&Actor::User, lab.text(TEXT), &[MASS]).unwrap();
    let wrong = MASS.replace("0.5", "5");
    let other = lab
        .propose(&Actor::User, lab.text(TEXT), &[&wrong])
        .unwrap();
    lab.test
        .write(|tx| {
            tx.execute(
                "UPDATE proposal SET check_results = replace(check_results, ?1, ?2) WHERE id = ?3",
                rusqlite::params![
                    first.records[0].to_string(),
                    other.records[0].to_string(),
                    first.proposal.proposal_id.to_string()
                ],
            )
            .map_err(StoreError::from)
        })
        .unwrap();
    let error = replayed(&lab, first.proposal.proposal_id).unwrap_err();
    assert!(
        matches!(error, RunError::Diverged(id) if id == other.records[0]),
        "{error:?}"
    );
}

/// The pendulum's mass with a quote that gives it and one that does not.
#[test]
fn a_quote_that_a_later_proposal_attached_is_not_in_the_replay() {
    let lab = Lab::new();
    let env = lab.world.env();
    let run = |input| propose(&lab.test, &env, &Actor::User, input).unwrap();
    let mut input = pendulum(lab.page);
    let cart = cart(&lab.world, lab.page).quotes.remove(0);
    input.quotes.push(cart.clone());
    let first = run(input);
    assert_eq!(first.quotes.len(), 1, "the other does not support it");
    let mut release = pendulum(lab.page);
    release.quotes = vec![cart];
    release.release = FactRelease::UserReleased;
    let later = run(release);
    assert_eq!(new_claim(&first), to_claim(&later));
    same(&lab, &first);
    same(&lab, &later);
}

fn to_claim(outcome: &ProposalOutcome) -> ClaimId {
    match outcome.recorded {
        Recorded::ReleasedExisting { to } => to,
        ref other => panic!("no release: {other:?}"),
    }
}

/// A supporting proposal of another device arrives after the first revision was removed here.
#[test]
fn a_draft_that_repeats_a_removed_revision_is_not_shown() {
    let lab = Lab::new();
    let claim = integrate(&lab.test, &lab.world, pendulum(lab.page));
    let first = lab.revision(claim);
    lab.correct(claim);
    let env = lab.world.env();
    let support = |text, kg| {
        let input = weighed(&lab.world, lab.page, &format!("notes/{text}.txt"), text, kg);
        let outcome = propose(&lab.test, &env, &Actor::User, input).unwrap();
        outcome.proposal_id
    };
    let of_current = support("0,60", 0.6);
    let of_first = support("0,50", 0.5);
    lab.test
        .write(|tx| {
            let (id, claim) = (first.to_string(), claim.to_string());
            tx.execute(
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 VALUES (?1, 'claim_revision', '2026-12-01T00:00:00Z', 'asked')",
                &[&id],
            )?;
            tx.execute(
                "UPDATE proposal SET claim_id = ?1 WHERE id = ?2",
                &[&claim, &of_first.to_string()],
            )
            .map_err(StoreError::from)
        })
        .unwrap();
    assert_eq!(replayed(&lab, of_first).unwrap().intake.draft, None);
    assert!(replayed(&lab, of_current).unwrap().intake.draft.is_some());
}

/// As a proposal was recorded before its outputs, disposition and accepted quotes were named.
fn as_recorded_before(lab: &Lab) {
    lab.test
        .write(|tx| {
            tx.execute(
                "UPDATE proposal SET check_results = json_remove(check_results, '$.model_records',
                 '$.disposition', '$.accepted')",
                &[],
            )
            .map_err(StoreError::from)
        })
        .unwrap();
}

#[test]
fn an_earlier_proposal_is_replayed_without_its_outputs() {
    let lab = Lab::new();
    let outcome = with_models(&lab).proposal;
    as_recorded_before(&lab);
    assert_eq!(same(&lab, &outcome).outputs, []);
}

#[test]
fn an_agent_may_not_replay_and_an_unknown_proposal_is_not_found() {
    let lab = Lab::new();
    let id = propose(
        &lab.test,
        &lab.world.env(),
        &Actor::User,
        pendulum(lab.page),
    )
    .unwrap()
    .proposal_id;
    let refused = lab
        .test
        .read(|db| Ok::<_, StoreError>(replay_intake(db, &agent(), id)))
        .unwrap();
    assert!(matches!(
        refused,
        Err(RunError::Knowledge(KbError::NotAllowed { .. }))
    ));
    assert!(matches!(
        replayed(&lab, Uuid::from_u128(9)),
        Err(RunError::Store(StoreError::NotFound { .. }))
    ));
}
