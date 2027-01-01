use brain_core::actor::Actor;
use brain_core::claim::ClaimType;
use brain_core::credibility::Level;
use brain_core::ids::{BlobId, SourceVersionId};
use brain_core::recheck::VerifiedBy;
use brain_store::archive_report::Holder;
use brain_store::db::Transactions;

use super::fixture::*;
use super::*;
use crate::full_copy::keep_full_copy;
use crate::read::quote_origin;
use crate::sources::add_source;

fn verification() -> LastVerification {
    LastVerification {
        at: at(START),
        device: "gerät".into(),
        version: SourceVersionId::from_uuid(uuid::Uuid::nil()),
        archive_hash: BlobId::of(b"v1"),
        by: VerifiedBy::Intake,
    }
}

#[test]
fn enum_values_use_their_serde_names() {
    assert_eq!(name(&ClaimType::MeasuredValue), "measured_value");
}

#[test]
fn an_unreachable_source_reads_as_the_last_verification_and_no_longer_reachable() {
    let state = RecheckState::Unreachable {
        last_success: verification(),
        attempted_at: at(1_900_000_000),
    };
    assert_eq!(
        recheck_text(&state),
        format!(
            "verified on {START_TEXT} against version {}, original no longer reachable",
            BlobId::of(b"v1")
        )
    );
}

#[test]
fn a_changed_source_names_the_new_version_and_the_last_verification() {
    let state = RecheckState::ToBeRechecked {
        reason: RecheckReason::SourceChanged {
            archive_hash: BlobId::of(b"v2"),
        },
        at: at(1_900_000_000),
        last_success: verification(),
    };
    let text = recheck_text(&state);
    assert!(text.starts_with("to be rechecked since "), "{text}");
    assert!(text.contains(&format!("source changed to version {}", BlobId::of(b"v2"))));
    assert!(text.contains(&format!("against version {}", BlobId::of(b"v1"))));
}

#[test]
fn freshness_names_its_state_and_its_date() {
    assert_eq!(
        freshness_json(&Freshness::Fresh {
            until: Some(at(START))
        }),
        json!({ "state": "fresh", "until": START_TEXT })
    );
    assert_eq!(
        freshness_json(&Freshness::Fresh { until: None }),
        json!({ "state": "fresh", "until": null })
    );
    assert_eq!(
        freshness_json(&Freshness::Expired { since: at(START) }),
        json!({ "state": "expired", "since": START_TEXT })
    );
}

#[test]
fn warnings_read_as_sentences() {
    let expired = Warning::Expired { since: at(START) };
    assert_eq!(
        warning_text(&expired),
        format!("expired since {START_TEXT}")
    );
    assert_eq!(warning_text(&Warning::ToBeRechecked), "to be rechecked");
}

#[test]
fn a_full_copy_location_names_its_holders_or_when_it_was_last_confirmed() {
    let known = ArchiveLocation::Known {
        holders: vec![Holder {
            device: DEVICE.into(),
            checked_at: at(START),
        }],
    };
    assert_eq!(
        location_text(&known),
        format!("held by {DEVICE} (reported {START_TEXT})")
    );
    let confirmed = ArchiveLocation::Unknown {
        last_checked: Some(at(START)),
    };
    assert_eq!(
        location_text(&confirmed),
        format!("location unknown, last confirmed {START_TEXT}")
    );
    let unknown = ArchiveLocation::Unknown { last_checked: None };
    assert_eq!(location_text(&unknown), "location unknown");
}

fn marker() -> RemovedMarker {
    RemovedMarker {
        id: "v-1".into(),
        kind: "source_version".into(),
        removed_at: at(START),
        reason: "Test".into(),
    }
}

#[test]
fn removed_content_is_shown_as_removed_with_its_reason() {
    assert_eq!(
        removed_json(&marker()),
        json!({ "removed": {
            "id": "v-1", "kind": "source_version", "removed_at": START_TEXT, "reason": "Test",
        }})
    );
}

#[test]
fn a_recheck_of_a_removed_quote_names_only_the_marker() {
    assert_eq!(
        recheck_json(&QuoteView::Removed(marker())),
        json!({ "removed": { "id": "v-1", "kind": "source_version" } })
    );
}

#[test]
fn a_rating_names_who_set_it_and_the_rule() {
    let user = Rating::by_user(Level::High, &["peer reviewed".to_owned()], at(START)).unwrap();
    assert_eq!(
        rating_json(&user),
        json!({
            "level": "high", "set_by": "user", "rule_id": null,
            "reasons": ["peer reviewed"], "at": START_TEXT,
        })
    );
    let rule = Rating {
        level: Level::Low,
        at: at(START),
        set_by: RatedBy::Rule("forum".into()),
        reasons: vec!["forum post".into()],
    };
    assert_eq!(rating_json(&rule)["set_by"], "rule");
    assert_eq!(rating_json(&rule)["rule_id"], "forum");

    let source = SourceId::from_uuid(uuid::Uuid::nil());
    let rated = SourceRating {
        rating: user.clone(),
        history: vec![rule.clone(), user.clone()],
    };
    assert_eq!(
        source_rating_json(source, &rated),
        json!({
            "source": source.to_string(),
            "rating": rating_json(&user),
            "history": [rating_json(&rule), rating_json(&user)],
        })
    );
}

#[test]
fn a_full_copy_outcome_says_whether_a_copy_was_made_and_for_which_version() {
    let version = SourceVersionId::from_uuid(uuid::Uuid::nil());
    let original = BlobId::of(b"v2");
    assert_eq!(
        full_copy_json(&FullCopyOutcome::Kept {
            version,
            original: original.clone()
        }),
        json!({ "made": true, "version": version.to_string(), "original_hash": original.as_str() })
    );
    let earlier = SourceVersionId::from_uuid(uuid::Uuid::max());
    assert_eq!(
        full_copy_json(&FullCopyOutcome::KeptForNewVersion {
            version,
            original: original.clone(),
            earlier,
        }),
        json!({
            "made": true, "version": version.to_string(), "original_hash": original.as_str(),
            "earlier_version": earlier.to_string(),
        })
    );
    assert_eq!(
        full_copy_json(&FullCopyOutcome::NotMade {
            reason: "unreachable".into()
        }),
        json!({ "made": false, "reason": "unreachable" })
    );
}

#[test]
fn a_fetched_source_carries_its_fingerprint_and_retrieval_details() {
    let (test, world) = (test_db(), World::new());
    let fetched = add_source(&test, &world.env(), &Actor::User, &request()).unwrap();
    let shown = fetched_json(&fetched);
    assert_eq!(keys(&shown), set(&["source", "version", "extraction"]));
    assert_eq!(
        shown["source"],
        json!({
            "id": fetched.source.id.to_string(), "locator": LOCATOR, "type": "text_file",
            "new": true, "keep_full_copy": false,
        })
    );
    assert_eq!(
        keys(&shown["version"]),
        set(&[
            "id",
            "new",
            "original_hash",
            "byte_size",
            "content_type",
            "retrieved_at",
            "retrieved_from",
        ])
    );
    assert_eq!(
        shown["version"]["original_hash"],
        BlobId::of(SOURCE.as_bytes()).as_str()
    );
    assert_eq!(shown["version"]["retrieved_at"], START_TEXT);
    assert_eq!(keys(&shown["extraction"]), set(&["id", "text_hash"]));
}

#[test]
fn a_claim_carries_its_header_credibility_freshness_and_quotes() {
    let (test, world) = (test_db(), World::new());
    let view = world.claim(&test);
    let shown = claim_json(&view);
    assert_eq!(
        keys(&shown),
        set(&[
            "id",
            "page",
            "type",
            "class",
            "kind",
            "fact_release",
            "status",
            "evidence_status",
            "valid_from",
            "valid_to",
            "recheck",
            "resting",
            "content",
            "content_withheld",
            "frames",
            "credibility",
            "freshness",
            "warnings",
            "quotes",
            "disagreements",
        ])
    );
    assert_eq!(shown["disagreements"], json!([]));
    assert_eq!(shown["id"], view.claim.id.to_string());
    assert_eq!(shown["page"]["title"], "Pendel");
    assert_eq!(shown["type"], "measured_value");
    assert!(shown["content"]["structured"].is_object());
    assert_eq!(
        keys(&shown["credibility"]),
        set(&["level", "independent_sources", "explanation"])
    );
    assert_eq!(shown["freshness"], freshness_json(&view.freshness));
    let origin = view.origins().next().unwrap();
    assert_eq!(shown["quotes"], json!([origin_json(origin)]));
}

#[test]
fn a_quote_origin_carries_its_evidence_fingerprints_and_recheck_state() {
    let (test, world) = (test_db(), World::new());
    let view = world.claim(&test);
    let origin = view.origins().next().unwrap();
    let shown = origin_json(origin);
    assert_eq!(
        keys(&shown),
        set(&[
            "id",
            "text",
            "language",
            "note",
            "withheld",
            "excerpt",
            "page",
            "path",
            "lines",
            "source",
            "primary_chain",
            "version",
            "extraction",
            "recheck",
            "last_verified",
            "failed_attempt_at",
            "verified",
            "verified_here",
            "removed_observations",
            "full_copy",
        ])
    );
    assert_eq!(shown["text"], QUOTE);
    assert_eq!(shown["note"], QUOTED_NOTE);
    assert_eq!(shown["source"]["rating"], "unrated");
    assert_eq!(shown["recheck"], recheck_text(&origin.recheck));
    assert_eq!(shown["verified"], true);
    assert_eq!(shown["full_copy"], Value::Null);

    let quote = test
        .read(|db| quote_origin(db, &world.env(), &Actor::User, origin.quote.id))
        .unwrap();
    assert_eq!(recheck_json(&quote), shown);
}

#[test]
fn a_kept_full_copy_names_the_source_the_outcome_and_where_the_copy_is() {
    let (test, world) = (test_db(), World::new());
    let view = world.claim(&test);
    let origin = view.origins().next().unwrap();
    let (source, quote) = (origin.source.id, origin.quote.id);
    let result = keep_full_copy(&test, &world.env(), &Actor::User, source).unwrap();
    assert_eq!(
        keep_full_copy_json(&result),
        json!({
            "source": { "id": source.to_string(), "locator": LOCATOR, "keep_full_copy": true },
            "full_copy": full_copy_json(&result.outcome),
        })
    );
    assert_eq!(keep_full_copy_json(&result)["full_copy"]["made"], true);

    let QuoteView::Present(origin) = test
        .read(|db| quote_origin(db, &world.env(), &Actor::User, quote))
        .unwrap()
    else {
        panic!("the quote was removed");
    };
    let copy = &origin_json(&origin)["full_copy"];
    assert_eq!(keys(copy), set(&["hash", "held_here", "location"]));
    assert_eq!(copy["hash"], BlobId::of(SOURCE.as_bytes()).as_str());
    assert_eq!(copy["held_here"], true);
}
