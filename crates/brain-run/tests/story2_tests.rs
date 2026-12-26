//! Quickstart "Story 2": contradictions are found at intake, opinions stand side by side, and an
//! intake can be replayed while nothing outside answers (T087, SC-014).

mod lab;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimStatus, ClaimType, Measure, StructuredValue, Value};
use brain_core::conflict::{Certainty, Finding};
use brain_core::error::PortError;
use brain_core::intake::Content;
use brain_kb::propose::{propose, ProposalInput};
use brain_kb::read::{ask, disagreements, held_by, viewpoints};
use brain_run::intake_replay::{replay_intake, Replayed, Said};
use brain_store::db::Transactions;
use brain_store::wiki_repo::QuoteRef;
use brain_store::StoreError;
use lab::common::*;
use lab::*;

/// The boiling point of water at 1 atm as `locator` gives it.
fn boiling(lab: &Lab, locator: &str, celsius: f64) -> ProposalInput {
    let text = format!("At a pressure of 1 atm water has a boiling point of {celsius} °C.");
    lab.world.permit.allow(locator);
    lab.world.serve(locator, &text);
    let measure = |value, unit: &str| Measure {
        value,
        unit: unit.into(),
        uncertainty: None,
    };
    let mut value = StructuredValue::new(
        Atom::Surface("water".into()),
        Some(Atom::Surface("boiling point".into())),
        Value::Measure(measure(celsius, "°C")),
    );
    value.scope = vec![Atom::Measure(measure(1.0, "atm"))];
    let mut input = pendulum(lab.page);
    input.ty = ClaimType::MeasuredValue;
    input.content = Content::Structured(value);
    input.quotes[0].source = text_source(locator);
    input.quotes[0].text = text;
    input.quotes[0].language = "en".into();
    input
}

#[test]
fn story_2_contradictions_opinions_and_replay() {
    let lab = Lab::new();
    let (test, env) = (&lab.test, lab.world.env());

    // 1. A claim with a source.
    let first = integrate(test, &lab.world, boiling(&lab, "notes/a.txt", 100.0));

    // 2. The same subject, property and scope with another value, as text a model reads.
    let mut input = boiling(&lab, "notes/b.txt", 90.0);
    let Content::Structured(value) = &input.content else {
        unreachable!("the claim is structured");
    };
    let structure = serde_json::to_string(value).unwrap();
    let text = "At one atmosphere water boils at ninety degrees Celsius.";
    input.content = Content::FreeText(text.into());
    let outcome = lab.propose(&Actor::User, input, &[&structure]).unwrap();
    let second = new_claim(&outcome.proposal);

    // 3. A disagreement links both, and `ask` shows both sides with their sources.
    let [Finding::Disagreement(found)] = &outcome.proposal.findings[..] else {
        panic!("one disagreement: {:?}", outcome.proposal.findings);
    };
    assert_eq!(found.certainty, Certainty::Confirmed);
    let mut sides = [first, second];
    sides.sort();
    assert_eq!(found.claims, sides);
    let answer = ask(test, &env, &Actor::User, "boiling point", Some("Physik")).unwrap();
    let mut shown: Vec<_> = answer.claims.iter().map(|view| view.claim.id).collect();
    shown.sort();
    assert_eq!(shown, sides);
    for view in &answer.claims {
        assert_eq!(view.claim.status, ClaimStatus::Disagreeing);
        assert_eq!(view.origins().count(), 1);
        assert_eq!(view.disagreements[0].id, found.id);
    }

    // 4. Two opinions on one topic: an overview, and no decision is requested.
    for (locator, holder, text) in [
        ("notes/m.txt", "Müller", "Teewasser muss sprudelnd kochen."),
        ("notes/s.txt", "Schmidt", "Teewasser darf nie kochen."),
    ] {
        let input = opinion(&lab.world, lab.page, locator, holder, text);
        let opinion = propose(test, &env, &Actor::User, input).unwrap();
        assert_eq!(opinion.findings, []);
    }
    let (overviews, open) = test
        .read(|db| {
            Ok::<_, brain_kb::KbError>((
                viewpoints(db, &env, &Actor::User, "Teewasser")?,
                disagreements(db, &env, &Actor::User, None)?,
            ))
        })
        .unwrap();
    let [overview] = &overviews[..] else {
        panic!("one topic: {overviews:?}");
    };
    let holders = overview.positions.iter().map(|view| held_by(view).unwrap());
    let holders: Vec<_> = holders.map(|position| position.holder.as_str()).collect();
    assert_eq!(holders, ["Müller", "Schmidt"]);
    let open: Vec<_> = open.iter().map(|view| view.disagreement.id).collect();
    assert_eq!(open, [found.id], "only the one about the boiling point");

    // Nothing outside answers any more: the source is gone, and the model has no answer left.
    lab.world.advance_days(30);
    lab.world.fetch.fail(
        "notes/b.txt",
        PortError::NotFound {
            port: "FetchPort",
            what: "notes/b.txt".into(),
        },
    );
    let calls = (lab.world.fetch.calls().len(), lab.model.requests().len());
    let replay = test
        .read(|db| {
            Ok::<_, StoreError>(replay_intake(
                db,
                &Actor::User,
                outcome.proposal.proposal_id,
            ))
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        (lab.world.fetch.calls().len(), lab.model.requests().len()),
        calls
    );
    assert_eq!(replay.intake.read_from.as_deref(), Some(text));
    assert_eq!(
        replay.intake.recorded,
        Some(outcome.proposal.recorded.clone())
    );
    assert_eq!(replay.changes.disagreements, std::slice::from_ref(found));
    let [Replayed::Present(output)] = &replay.outputs[..] else {
        panic!("one output: {:?}", replay.outputs);
    };
    assert!(matches!(output.said, Said::Structure(Some(_))));
    assert_eq!(output.record.identity, identity());
    // The recorded verification keeps its time and verifier: it is not a fresh one.
    let [QuoteRef::Present(quote)] = &replay.changes.quotes[..] else {
        panic!("one quote: {:?}", replay.changes.quotes);
    };
    let verified = &outcome.proposal.checks.verified_quotes[0].verified;
    assert_eq!(quote.verified_at, verified.verified_at());
    assert!(quote.verified_at < lab.world.clock_now());
    assert_eq!(quote.verifier_version, verified.verifier_version());
    let [Replayed::Present(source)] = &replay.sources[..] else {
        panic!("one source: {:?}", replay.sources);
    };
    assert_eq!(source.version.retrieved_from, "notes/b.txt");
}
