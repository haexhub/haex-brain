use super::*;

fn hash(byte: u8) -> ArchiveHash {
    BlobId::of(&[byte])
}

#[test]
fn blob_id_is_the_sha256_of_the_bytes() {
    assert_eq!(
        BlobId::of(b"").as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        BlobId::of(b"abc").as_str(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn blob_id_parse_accepts_only_lowercase_sha256_hex() {
    let id = BlobId::of(b"abc");
    assert_eq!(BlobId::parse(id.as_str()).unwrap(), id);
    assert!(BlobId::parse("").is_err());
    assert!(BlobId::parse("abc").is_err());
    assert!(BlobId::parse(&id.as_str().to_uppercase()).is_err());
    assert!(BlobId::parse(&"g".repeat(64)).is_err());
}

#[test]
fn blob_id_deserialization_validates_and_keeps_string_representation() {
    let id = BlobId::of(b"abc");
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(serde_json::from_str::<BlobId>(&json).unwrap(), id);
    assert!(serde_json::from_str::<BlobId>(r#""abc""#).is_err());
}

#[test]
fn random_ids_differ() {
    assert_ne!(SourceId::new_random(), SourceId::new_random());
}

#[test]
fn own_content_has_origin_id_equal_to_id() {
    let id = new_id();
    let ids = EntityIds::own(id);
    assert_eq!(ids.id(), id);
    assert_eq!(ids.origin_id(), id);
}

#[test]
fn imported_content_keeps_its_origin_id() {
    let id = new_id();
    let origin = new_id();
    let ids = EntityIds::imported(id, origin);
    assert_eq!(ids.id(), id);
    assert_eq!(ids.origin_id(), origin);
}

#[test]
fn source_version_id_is_stable() {
    let source = SourceId::new_random();
    let a = SourceVersionId::derive(&source, &hash(1));
    let b = SourceVersionId::derive(&source, &hash(1));
    assert_eq!(a, b);
}

#[test]
fn source_version_id_differs_when_archive_bytes_differ() {
    let source = SourceId::new_random();
    assert_ne!(
        SourceVersionId::derive(&source, &hash(1)),
        SourceVersionId::derive(&source, &hash(2))
    );
}

#[test]
fn identical_bytes_from_different_sources_are_distinct_versions() {
    let first = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let second = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    assert_ne!(first, second);
}

#[test]
fn quote_id_is_stable_and_depends_on_version_and_span() {
    let version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let other_version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let span = NormalizedSpan::new(10, 40).unwrap();
    let other_span = NormalizedSpan::new(10, 41).unwrap();

    assert_eq!(
        QuoteId::derive(&version, &span),
        QuoteId::derive(&version, &span)
    );
    assert_ne!(
        QuoteId::derive(&version, &span),
        QuoteId::derive(&version, &other_span)
    );
    assert_ne!(
        QuoteId::derive(&version, &span),
        QuoteId::derive(&other_version, &span)
    );
}

#[test]
fn derived_ids_of_different_kinds_never_collide() {
    // Same raw inputs, different kind: domain separation keeps the namespaces apart.
    let source = SourceId::new_random();
    let version = SourceVersionId::derive(&source, &hash(1));
    let span = NormalizedSpan::new(0, 1).unwrap();
    assert_ne!(
        version.as_uuid(),
        QuoteId::derive(&version, &span).as_uuid()
    );
}

#[test]
fn span_must_be_non_empty_and_ordered() {
    assert!(NormalizedSpan::new(5, 5).is_err());
    assert!(NormalizedSpan::new(6, 5).is_err());
    assert!(NormalizedSpan::new(5, 6).is_ok());
}

#[test]
fn normalized_span_deserialization_preserves_the_non_empty_range_invariant() {
    let span = NormalizedSpan::new(5, 6).unwrap();
    let json = serde_json::to_string(&span).unwrap();
    assert_eq!(serde_json::from_str::<NormalizedSpan>(&json).unwrap(), span);
    assert!(serde_json::from_str::<NormalizedSpan>(r#"{"start":6,"end":5}"#).is_err());
    assert!(serde_json::from_str::<NormalizedSpan>(r#"{"start":5,"end":5}"#).is_err());
}

#[test]
fn locator_normalisation_folds_url_variants() {
    assert_eq!(
        normalize_locator("  HTTPS://Example.ORG:443/Docs/Page/#intro "),
        "https://example.org/Docs/Page"
    );
    assert_eq!(
        normalize_locator("http://example.org:80"),
        "http://example.org"
    );
    assert_eq!(
        normalize_locator("https://example.org/"),
        "https://example.org"
    );
    assert_eq!(
        normalize_locator("https://example.org:8443/a?b=1"),
        "https://example.org:8443/a?b=1"
    );
    assert_eq!(normalize_locator("notes/readme.txt/"), "notes/readme.txt");
    assert_eq!(
        normalize_locator("https://User:Pass@EXAMPLE.org:443/doc"),
        "https://User:Pass@example.org/doc"
    );
    assert_eq!(
        normalize_locator("https://[2001:DB8::1]:443/doc"),
        "https://[2001:db8::1]/doc"
    );
}

#[test]
fn cross_wiki_deserialization_normalizes_locator_like_the_constructor() {
    let expected = CrossWikiKey::new(
        hash(7),
        "https://example.org/doc",
        NormalizedSpan::new(1, 4).unwrap(),
    );
    let mut serialized = serde_json::to_value(&expected).unwrap();
    serialized["locator"] = serde_json::Value::String("HTTPS://EXAMPLE.ORG/doc#top".into());
    let deserialized: CrossWikiKey = serde_json::from_value(serialized).unwrap();
    assert!(deserialized.matches(&expected));
}

#[test]
fn wikis_match_by_archive_hash_locator_and_span_not_by_ids() {
    // Two wikis hold the same document under different random source ids.
    let source_a = SourceId::new_random();
    let source_b = SourceId::new_random();
    let archive = hash(7);
    let version_a = SourceVersionId::derive(&source_a, &archive);
    let version_b = SourceVersionId::derive(&source_b, &archive);
    let span = NormalizedSpan::new(100, 180).unwrap();

    // The local ids differ ...
    assert_ne!(source_a, source_b);
    assert_ne!(version_a, version_b);
    assert_ne!(
        QuoteId::derive(&version_a, &span),
        QuoteId::derive(&version_b, &span)
    );

    // ... yet the cross-wiki keys are equal.
    let key_a = CrossWikiKey::new(archive.clone(), "https://Example.org/doc#top", span);
    let key_b = CrossWikiKey::new(archive, "https://example.org/doc/", span);
    assert!(key_a.matches(&key_b));
}

#[test]
fn cross_wiki_match_needs_every_component() {
    let span = NormalizedSpan::new(0, 10).unwrap();
    let base = CrossWikiKey::new(hash(1), "https://example.org/a", span);
    assert!(!base.matches(&CrossWikiKey::new(hash(2), "https://example.org/a", span)));
    assert!(!base.matches(&CrossWikiKey::new(hash(1), "https://example.org/b", span)));
    assert!(!base.matches(&CrossWikiKey::new(
        hash(1),
        "https://example.org/a",
        NormalizedSpan::new(0, 11).unwrap()
    )));
}

#[test]
fn derivation_is_pinned_to_fixed_vectors() {
    // Persisted ids must never change between releases; a failing vector means the
    // derivation changed and existing wikis would stop matching.
    let source = SourceId::from_uuid(Uuid::from_u128(1));
    let version = SourceVersionId::derive(&source, &BlobId::of(b"abc"));
    let quote = QuoteId::derive(&version, &NormalizedSpan::new(3, 9).unwrap());
    assert_eq!(version.to_string(), "cc976eab-cb53-56d8-a9b0-4dad409b3a3a");
    assert_eq!(quote.to_string(), "23544a56-7576-50f9-b1b7-61cc223cccce");
}

#[test]
fn claim_and_page_ids_are_random_and_distinct() {
    assert_ne!(ClaimId::new_random(), ClaimId::new_random());
    assert_ne!(PageId::new_random(), PageId::new_random());
    assert_ne!(DisagreementId::new_random(), DisagreementId::new_random());
}
