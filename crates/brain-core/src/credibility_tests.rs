use super::*;
use crate::error::ValidationError;
use crate::ids::SourceId;
use crate::ports::Timestamp;
use uuid::Uuid;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds)
}

fn rules() -> Rules {
    Rules::builtin().expect("builtin rules load")
}

fn id(n: u128) -> SourceId {
    SourceId::from_uuid(Uuid::from_u128(n))
}

fn node(n: u128, kind: Option<&str>, relies_on: &[u128]) -> SourceNode {
    SourceNode {
        id: id(n),
        relies_on: relies_on.iter().map(|r| id(*r)).collect(),
        rating: rules().rate_publisher(kind, at(1)),
    }
}

// Rules by publisher kind

#[test]
fn the_rating_follows_the_published_rule_for_the_kind_of_publisher() {
    let rules = rules();
    for (kind, level) in [
        ("standards_body", Level::High),
        ("university_publication", Level::Medium),
        ("reference_work", Level::Medium),
        ("tabloid", Level::Low),
    ] {
        let rating = rules.rate_publisher(Some(kind), at(10));
        assert_eq!(rating.level, level, "{kind}");
        assert_eq!(rating.set_by, RatedBy::Rule(kind.to_owned()));
        assert!(!rating.reasons.is_empty(), "{kind} states its reason");
        assert_eq!(rating.at, at(10));
    }
}

#[test]
fn an_unknown_or_missing_publisher_starts_unrated_and_says_so() {
    let rules = rules();
    for kind in [None, Some("garden_club")] {
        let rating = rules.rate_publisher(kind, at(1));
        assert_eq!(rating.level, Level::Unrated);
        assert_eq!(rating.set_by, RatedBy::Rule("unrated".into()));
        assert!(
            rating.reasons[0].contains("no published rule"),
            "{rating:?}"
        );
    }
    assert_eq!(Level::Unrated.label(), "unrated");
}

#[test]
fn the_rules_are_validated_when_they_are_read() {
    let ok = "[corroboration]\nmin_independent_sources = 2\nmin_level = \"medium\"\nraises_to = \"high\"\n";
    Rules::from_toml(ok).unwrap();
    for bad in [
        format!("{ok}[[publisher_kind]]\nid = \"a\"\nlevel = \"unrated\"\nreason = \"x\"\n"),
        format!("{ok}[[publisher_kind]]\nid = \"a\"\nlevel = \"low\"\nreason = \"\"\n"),
        format!("{ok}[[publisher_kind]]\nid = \"a\"\nlevel = \"low\"\nreason = \"x\"\n[[publisher_kind]]\nid = \"a\"\nlevel = \"low\"\nreason = \"x\"\n"),
        ok.replace("min_independent_sources = 2", "min_independent_sources = 1"),
        ok.replace("raises_to = \"high\"", "raises_to = \"low\""),
        "nonsense".to_owned(),
    ] {
        assert!(Rules::from_toml(&bad).is_err(), "{bad}");
    }
}

#[test]
fn levels_are_ordered_from_unrated_up_to_high() {
    assert!(Level::Unrated < Level::Low);
    assert!(Level::Low < Level::Medium);
    assert!(Level::Medium < Level::High);
}

// History and override

#[test]
fn a_user_rating_takes_precedence_and_the_history_is_kept() {
    let rules = rules();
    let mut history = RatingHistory::new(rules.rate_publisher(Some("tabloid"), at(1)));
    assert_eq!(history.current().level, Level::Low);

    history
        .override_by_user(Level::High, "I know this author personally", at(2))
        .unwrap();
    assert_eq!(history.current().level, Level::High);
    assert_eq!(history.current().set_by, RatedBy::User);

    // A later rule rating (a new rule edition) does not outrank the user.
    history.record_rule_rating(rules.rate_publisher(Some("standards_body"), at(3)));
    assert_eq!(history.current().level, Level::High);
    assert_eq!(history.current().set_by, RatedBy::User);

    let levels: Vec<Level> = history.entries().iter().map(|r| r.level).collect();
    assert_eq!(levels, vec![Level::Low, Level::High, Level::High]);
}

#[test]
fn without_an_override_the_latest_rule_rating_counts() {
    let rules = rules();
    let mut history = RatingHistory::new(rules.rate_publisher(None, at(1)));
    assert_eq!(history.current().level, Level::Unrated);
    history.record_rule_rating(rules.rate_publisher(Some("reference_work"), at(2)));
    assert_eq!(history.current().level, Level::Medium);
}

#[test]
fn an_override_needs_a_stated_reason() {
    let mut history = RatingHistory::new(rules().rate_publisher(None, at(1)));
    assert_eq!(
        history
            .override_by_user(Level::Low, "  ", at(2))
            .unwrap_err(),
        ValidationError::EmptyField("reasons")
    );
    assert_eq!(history.entries().len(), 1);
}

// Independence

#[test]
fn sources_that_repeat_one_another_count_as_one() {
    let primary = node(1, Some("university_publication"), &[]);
    let copy_a = node(2, Some("news_media"), &[1]);
    let copy_b = node(3, Some("tabloid"), &[1]);
    let other = node(4, Some("reference_work"), &[]);

    assert_eq!(independent_count(std::slice::from_ref(&primary)), 1);
    assert_eq!(
        independent_count(&[primary.clone(), copy_a.clone(), copy_b.clone()]),
        1
    );
    assert_eq!(independent_count(&[primary, copy_a, copy_b, other]), 2);
}

#[test]
fn a_chain_and_a_cycle_are_one_group_and_the_primary_need_not_be_listed() {
    let chain = [node(1, None, &[]), node(2, None, &[1]), node(3, None, &[2])];
    assert_eq!(independent_count(&chain), 1);
    let cycle = [node(1, None, &[2]), node(2, None, &[1])];
    assert_eq!(independent_count(&cycle), 1);
    let unlisted_primary = [node(2, None, &[99]), node(3, None, &[99])];
    assert_eq!(independent_count(&unlisted_primary), 1);
    assert_eq!(
        independent_count(&[node(2, None, &[99]), node(3, None, &[98])]),
        2
    );
}

#[test]
fn the_same_source_listed_twice_counts_once() {
    let a = node(1, Some("tabloid"), &[]);
    assert_eq!(independent_count(&[a.clone(), a]), 1);
}

#[test]
fn evidence_status_follows_the_independent_sources() {
    let rules = rules();
    assert_eq!(
        evidence_status(&rules, &[]),
        crate::claim::EvidenceStatus::SingleSource
    );
    assert_eq!(
        evidence_status(&rules, &[node(1, None, &[]), node(2, None, &[])]),
        crate::claim::EvidenceStatus::SingleSource
    );
    assert_eq!(
        evidence_status(
            &rules,
            &[
                node(1, Some("reference_work"), &[]),
                node(2, Some("university_publication"), &[])
            ]
        ),
        crate::claim::EvidenceStatus::Corroborated
    );
}

// Claim credibility

#[test]
fn a_claim_takes_the_level_of_its_best_independent_source() {
    let rules = rules();
    let result = claim_credibility(
        &rules,
        &[
            node(1, Some("tabloid"), &[]),
            node(2, Some("reference_work"), &[]),
        ],
    );
    assert_eq!(result.level, Level::Medium);
    assert_eq!(result.independent_sources, 2);
}

#[test]
fn a_claim_from_unrated_sources_only_is_unrated() {
    let result = claim_credibility(&rules(), &[node(1, None, &[]), node(2, None, &[])]);
    assert_eq!(result.level, Level::Unrated);
    assert_eq!(result.independent_sources, 2);
    assert!(result.explain().contains("unrated"));
}

#[test]
fn a_claim_without_sources_is_unrated_with_none_independent() {
    let result = claim_credibility(&rules(), &[]);
    assert_eq!(result.level, Level::Unrated);
    assert_eq!(result.independent_sources, 0);
}

#[test]
fn independent_sources_at_medium_raise_the_claim_but_copies_do_not() {
    let rules = rules();
    let independent = claim_credibility(
        &rules,
        &[
            node(1, Some("university_publication"), &[]),
            node(2, Some("reference_work"), &[]),
        ],
    );
    assert_eq!(independent.level, Level::High);

    let copies = claim_credibility(
        &rules,
        &[
            node(1, Some("university_publication"), &[]),
            node(2, Some("reference_work"), &[1]),
        ],
    );
    assert_eq!(copies.level, Level::Medium);
    assert_eq!(copies.independent_sources, 1);

    let weak = claim_credibility(
        &rules,
        &[node(1, Some("tabloid"), &[]), node(2, Some("tabloid"), &[])],
    );
    assert_eq!(weak.level, Level::Low, "two low sources stay low");
}

#[test]
fn a_secondary_source_that_relies_on_a_stronger_primary_is_judged_by_the_group() {
    let result = claim_credibility(
        &rules(),
        &[
            node(1, Some("standards_body"), &[]),
            node(2, Some("tabloid"), &[1]),
        ],
    );
    assert_eq!(result.level, Level::High);
    assert_eq!(result.independent_sources, 1);
}

#[test]
fn a_user_rating_changes_the_claim_through_the_source_rating() {
    let rules = rules();
    let mut history = RatingHistory::new(rules.rate_publisher(Some("tabloid"), at(1)));
    history
        .override_by_user(Level::High, "verified by hand", at(2))
        .unwrap();
    let source = SourceNode {
        id: id(1),
        relies_on: vec![],
        rating: history.current().clone(),
    };
    assert_eq!(claim_credibility(&rules, &[source]).level, Level::High);
}

// Explanation

#[test]
fn the_explanation_is_the_same_for_the_same_sources_in_any_order() {
    let rules = rules();
    let a = node(1, Some("university_publication"), &[]);
    let b = node(2, Some("reference_work"), &[]);
    let c = node(3, Some("tabloid"), &[1]);
    let forward = claim_credibility(&rules, &[a.clone(), b.clone(), c.clone()]);
    let backward = claim_credibility(&rules, &[c, b, a]);
    assert_eq!(forward, backward);
    assert_eq!(forward.explain(), backward.explain());
}

#[test]
fn the_explanation_reproduces_the_level_without_the_sources() {
    let rules = rules();
    let sets: Vec<Vec<SourceNode>> = vec![
        vec![],
        vec![node(1, None, &[])],
        vec![node(1, Some("tabloid"), &[])],
        vec![
            node(1, Some("university_publication"), &[]),
            node(2, Some("reference_work"), &[]),
        ],
        vec![
            node(1, Some("university_publication"), &[]),
            node(2, Some("reference_work"), &[1]),
        ],
        vec![
            node(1, Some("standards_body"), &[]),
            node(2, Some("tabloid"), &[]),
        ],
    ];
    for sources in sets {
        let result = claim_credibility(&rules, &sources);
        assert_eq!(
            result.explanation.reproduce(&rules),
            result.level,
            "{}",
            result.explain()
        );
    }
}

#[test]
fn the_explanation_names_each_source_its_rule_and_the_corroboration() {
    let rules = rules();
    let result = claim_credibility(
        &rules,
        &[
            node(1, Some("university_publication"), &[]),
            node(2, Some("reference_work"), &[]),
        ],
    );
    let text = result.explain();
    assert!(text.contains("university_publication"), "{text}");
    assert!(text.contains("reference_work"), "{text}");
    assert!(text.contains("2 independent"), "{text}");
    assert!(text.ends_with("credibility: high"), "{text}");

    let mut history = RatingHistory::new(rules.rate_publisher(None, at(1)));
    history
        .override_by_user(Level::Low, "seen it fail", at(2))
        .unwrap();
    let source = SourceNode {
        id: id(7),
        relies_on: vec![],
        rating: history.current().clone(),
    };
    let text = claim_credibility(&rules, &[source]).explain();
    assert!(text.contains("set by the user"), "{text}");
}
