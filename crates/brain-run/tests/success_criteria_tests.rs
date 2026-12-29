//! Story 1 and 2 evaluation sets (T138). See evals/sets/README.md for the limits of each score.

mod lab;

use brain_core::actor::Actor;
use brain_core::claim::{Atom, ClaimKind, ClaimType, PartialDate, Polarity};
use brain_core::conflict::{Certainty, Difference, Finding, Status};
use brain_core::intake::{Check, Content, Stage};
use brain_core::lang::HedgeKind;
use brain_kb::json::claim_json;
use brain_kb::propose::propose;
use brain_kb::read::{ask, disagreements, held_by, viewpoints, where_from};
use brain_store::db::Transactions;
use lab::common::*;
use lab::{Lab, CONFLICT};

#[test]
fn bilingual_mistranslations_fail_validation_while_controls_integrate() {
    let rows: Vec<(&str, &str, &str, f64, f64)> = serde_json::from_str(include_str!(
        "../../../evals/sets/translation-pairs/cases.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 12);
    for (trap, de, en, right, wrong) in rows {
        let lab = Lab::new();
        for (lang, subject, text) in [
            ("de", "Pendel", format!("Das Pendel hat die Masse {de} kg.")),
            (
                "en",
                "pendulum",
                format!("The pendulum has a mass of {en} kg."),
            ),
        ] {
            // Scale words alone carry no machine-readable quantity. The positive
            // control spells out the intended amount in digits in the same language.
            for valid in [false, true] {
                let path = format!("notes/{lang}-{valid}.txt");
                lab.world.permit.allow(&path);
                let text = if valid && trap == "scale" {
                    text.replace(if lang == "de" { de } else { en }, &right.to_string())
                } else {
                    text.clone()
                };
                lab.world.serve(&path, &text);
                let mut value = mass(if valid { right } else { wrong });
                value.subject = Atom::Surface(subject.into());
                if valid {
                    match trap {
                        "negative" => value.polarity = Polarity::Negated,
                        "approximate" => {
                            value.qualification.insert(HedgeKind::Approximation);
                        }
                        "value" | "scale" => (),
                        _ => panic!("unknown trap {trap}"),
                    }
                }
                let mut input = pendulum(lab.page);
                input.content = Content::Structured(value);
                input.quotes[0].source = text_source(&path);
                input.quotes[0].language = lang.into();
                input.quotes[0].text = text.clone();
                let result = propose(&lab.test, &lab.world.env(), &Actor::User, input).unwrap();
                assert_eq!(result.checks.quote, Check::Passed, "{text}");
                if valid {
                    assert_eq!(
                        result.stage,
                        Stage::Integrated,
                        "{text}: {:?}",
                        result.rejection
                    );
                } else {
                    assert_eq!(result.checks.validation, Check::Failed, "{text}");
                    assert_eq!(result.stage, Stage::Rejected, "{text}");
                }
            }
        }
    }
}

#[test]
fn seeded_disagreements_are_open_and_show_both_sources() {
    let cases: Vec<(&str, u32, u32)> = serde_json::from_str(include_str!(
        "../../../evals/sets/seeded-contradictions/cases.json"
    ))
    .unwrap();
    let scopes: Vec<(&str, &str, &str)> =
        serde_json::from_str(include_str!("../../../evals/sets/scoped-claims/cases.json")).unwrap();
    assert_eq!((cases.len(), scopes.len()), (10, 10));
    let (mut detected, mut scoped, mut spurious) = (0, 0, 0);
    for ((subject, a, b), (other, left, right)) in cases.into_iter().zip(scopes) {
        let lab = Lab::new();
        let env = lab.world.env();
        // One contradiction, one scoped comparison and six unrelated claims per batch.
        let mut batch = vec![
            (subject, a, ""),
            (subject, b, ""),
            (other, 1, left),
            (other, 2, right),
        ];
        for name in ["Brett", "Haken", "Hebel", "Block", "Trommel", "Gewicht"] {
            batch.push((name, a, ""));
        }
        let mut ids = Vec::new();
        for (i, (name, kg, scope)) in batch.into_iter().enumerate() {
            let path = format!("notes/{i}.txt");
            let description = format!("{name} {scope}");
            let text = format!("{} hat die Masse {kg} kg.", description.trim_end());
            lab.world.permit.allow(&path);
            lab.world.serve(&path, &text);
            let mut input = pendulum(lab.page);
            let mut value = mass(kg.into());
            value.subject = Atom::Surface(name.into());
            if !scope.is_empty() {
                value.scope.push(Atom::Surface(scope.into()));
            }
            input.content = Content::Structured(value);
            input.quotes[0].source = text_source(&path);
            input.quotes[0].text = text;
            let result = propose(&lab.test, &env, &Actor::User, input).unwrap();
            assert!(result.upkeep_failed.is_none());
            ids.push(new_claim(&result));
            assert_eq!(result.checks.validation, Check::Passed);
            assert!(result.findings.len() <= 1, "{name}");
            for finding in result.findings {
                match finding {
                    Finding::Disagreement(d) if i == 1 => {
                        assert!(ids.iter().all(|id| d.claims.contains(id)));
                        assert_eq!(d.status, Status::Open);
                        assert_eq!(d.certainty, Certainty::Confirmed);
                        detected += 1;
                    }
                    Finding::Disagreement(_) => spurious += 1,
                    Finding::Scoped(pair) if i == 3 => {
                        assert_eq!(pair.by, Difference::Scope);
                        assert!(ids[2..].iter().all(|id| pair.claims.contains(id)));
                        scoped += 1;
                    }
                    Finding::Scoped(_) => panic!("unexpected scope for {name}"),
                }
            }
        }
        let open = lab
            .test
            .read(|db| disagreements(db, &env, &Actor::User, None))
            .unwrap();
        assert_eq!(open.len(), 1, "{subject}");
        assert_eq!(open[0].disagreement.status, Status::Open);
        let mut paths = open[0].claims.each_ref().map(|c| {
            assert_eq!(c.claim.kind, ClaimKind::Fact);
            only_origin(c).source.locator.as_str()
        });
        paths.sort();
        assert_eq!(paths, ["notes/0.txt", "notes/1.txt"]);
    }
    println!("confirmed cases {detected}/10, scoped {scoped}/10, false alarms {spurious}/100");
    assert!((9..=10).contains(&detected) && (8..=10).contains(&scoped) && spurious <= 5);
}

#[test]
fn opinions_keep_attribution_without_opening_a_disagreement() {
    let topics: Vec<(&str, &str, &str, &str, &str)> =
        serde_json::from_str(include_str!("../../../evals/sets/opinions/cases.json")).unwrap();
    assert_eq!(topics.len(), 3);
    for (topic, a, first, b, second) in topics {
        let lab = Lab::new();
        let env = lab.world.env();
        for (name, text) in [(a, first), (b, second)] {
            let input = opinion(
                &lab.world,
                lab.page,
                &format!("notes/{name}.txt"),
                name,
                text,
            );
            let outcome = propose(&lab.test, &env, &Actor::User, input).unwrap();
            assert!(outcome.findings.is_empty());
            new_claim(&outcome);
        }
        let views = lab
            .test
            .read(|db| viewpoints(db, &env, &Actor::User, topic))
            .unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].positions.len(), 2);
        for (name, text) in [(a, first), (b, second)] {
            let view = views[0]
                .positions
                .iter()
                .find(|v| held_by(v).unwrap().holder == name)
                .unwrap();
            assert_eq!(view.claim.kind, ClaimKind::Position);
            assert_eq!(only_origin(view).quote.text, text);
            assert!(view.disagreements.is_empty());
        }
    }
}

#[test]
fn consensus_is_a_dated_position() {
    let cases: Vec<(&str, i32, &str)> =
        serde_json::from_str(include_str!("../../../evals/sets/consensus/cases.json")).unwrap();
    let lab = Lab::new();
    assert_eq!(cases.len(), 3);
    for (name, year, text) in cases {
        let mut input = opinion(
            &lab.world,
            lab.page,
            &format!("notes/{name}.txt"),
            name,
            text,
        );
        input.ty = ClaimType::Assessment;
        input.position.as_mut().unwrap().given_on = Some(PartialDate {
            year,
            month: None,
            day: None,
        });
        let id = integrate(&lab.test, &lab.world, input);
        let view = lab
            .test
            .read(|db| where_from(db, &lab.world.env(), &Actor::User, id))
            .unwrap();
        assert_eq!(view.claim.kind, ClaimKind::Position);
        let position = held_by(&view).unwrap();
        assert_eq!(position.holder, name);
        assert_eq!(position.given_on.unwrap().year, year);
    }
}

#[test]
fn scripted_free_text_candidates_remain_possible_and_never_promote_the_text() {
    let cases: Vec<&str> = serde_json::from_str(include_str!(
        "../../../evals/sets/facts-vs-positions/cases.json"
    ))
    .unwrap();
    assert_eq!(cases.len(), 10);
    for text in cases {
        let lab = Lab::new();
        let fact = integrate(&lab.test, &lab.world, pendulum(lab.page));
        let path = "notes/alternative.txt";
        lab.world.permit.allow(path);
        lab.world.serve(path, text);
        let mut input = lab.text(text);
        input.quotes[0].source = text_source(path);
        input.quotes[0].text = text.into();
        let outcome = lab
            .propose(&Actor::User, input, &["null", CONFLICT])
            .unwrap();
        let id = new_claim(&outcome.proposal);
        let view = lab
            .test
            .read(|db| where_from(db, &lab.world.env(), &Actor::User, id))
            .unwrap();
        assert_eq!(view.claim.kind, ClaimKind::Position);
        assert_eq!(view.disagreements.len(), 1);
        assert_eq!(view.disagreements[0].other, fact);
        assert_eq!(view.disagreements[0].certainty, Certainty::Possible);
    }
}

#[test]
fn missing_topics_produce_gaps_in_a_populated_wiki() {
    let lab = Lab::new();
    let fact = integrate(&lab.test, &lab.world, pendulum(lab.page));
    let query = |q| ask(&lab.test, &lab.world.env(), &Actor::User, q, None).unwrap();
    assert_eq!(query("Masse").claims[0].claim.id, fact);
    let questions = include_str!("../../../evals/sets/knowledge-gaps/questions.txt");
    assert_eq!(questions.lines().count(), 20);
    for question in questions.lines() {
        let answer = query(question);
        assert!(
            answer.claims.is_empty() && !answer.gaps.is_empty(),
            "{question}"
        );
    }
}

#[test]
fn source_removal_marks_only_the_affected_references() {
    let cases: Vec<&str> =
        serde_json::from_str(include_str!("../../../evals/sets/removal/cases.json")).unwrap();
    assert_eq!(cases, ["pendulum", "cart", "both"]);
    for case in cases {
        let lab = Lab::new();
        let first = integrate(&lab.test, &lab.world, pendulum(lab.page));
        let second = integrate(&lab.test, &lab.world, length(lab.page));
        let third = integrate(&lab.test, &lab.world, cart(&lab.world, lab.page));
        let view = |id| {
            lab.test
                .read(|db| where_from(db, &lab.world.env(), &Actor::User, id))
                .unwrap()
        };
        let remove = |id| lab.remove(only_origin(&view(id)).version.id.as_uuid());
        if case != "cart" {
            remove(first);
        }
        if case != "pendulum" {
            remove(third);
        }
        for (id, source) in [(first, "pendulum"), (second, "pendulum"), (third, "cart")] {
            let result = view(id);
            if source == case || case == "both" {
                assert_eq!(
                    claim_json(&result)["quotes"][0]["removed"]["reason"],
                    "asked"
                );
                assert_eq!(result.origins().count(), 0);
            } else {
                assert_eq!(
                    only_origin(&result).source.locator,
                    if source == "cart" { CART } else { LOCATOR }
                );
            }
        }
    }
}

#[test]
fn publisher_order_and_reasons_match_the_reference_tiers() {
    let tiers: Vec<Vec<&str>> = serde_json::from_str(include_str!(
        "../../../evals/sets/credibility-ranking/tiers.json"
    ))
    .unwrap();
    let world = World::new();
    let rate = |kind| {
        let rating = world.rules.rate_publisher(Some(kind), world.clock_now());
        assert!(!rating.reasons.is_empty() && rating.reasons.iter().all(|r| !r.trim().is_empty()));
        assert_ne!(rating.level, brain_core::credibility::Level::Unrated);
        rating.level
    };
    let (mut correct, mut total) = (0, 0);
    for (i, tier) in tiers.iter().enumerate() {
        for &higher in tier {
            for &lower in tiers[i + 1..].iter().flatten() {
                correct += usize::from(rate(higher) > rate(lower));
                total += 1;
            }
        }
    }
    println!("publisher ordering {correct}/{total}");
    assert_eq!(total, 27);
    assert!(correct * 100 >= total * 85);
}
