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
fn fresh_ids_sort_in_the_order_they_were_created() {
    let ids: Vec<_> = (0..100).map(|_| new_id()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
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
fn quote_id_is_stable_and_depends_on_the_version_of_its_extraction_and_span() {
    let text = fingerprint(b"text", "plain/1");
    let version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let other_version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let extraction = SourceExtractionId::derive(&version, None, &text);
    let other_extraction = SourceExtractionId::derive(&other_version, None, &text);
    let span = NormalizedSpan::new(10, 40).unwrap();
    let other_span = NormalizedSpan::new(10, 41).unwrap();

    assert_eq!(
        QuoteId::derive_in_extraction(&extraction, &span),
        QuoteId::derive_in_extraction(&extraction, &span)
    );
    assert_ne!(
        QuoteId::derive_in_extraction(&extraction, &span),
        QuoteId::derive_in_extraction(&extraction, &other_span)
    );
    assert_ne!(
        QuoteId::derive_in_extraction(&extraction, &span),
        QuoteId::derive_in_extraction(&other_extraction, &span)
    );
}

#[test]
fn derived_ids_of_different_kinds_never_collide() {
    // Same raw inputs, different kind: domain separation keeps the namespaces apart.
    let source = SourceId::new_random();
    let version = SourceVersionId::derive(&source, &hash(1));
    let span = NormalizedSpan::new(0, 1).unwrap();
    let extraction = SourceExtractionId::from_uuid(version.as_uuid());
    assert_ne!(
        extraction.as_uuid(),
        QuoteId::derive_in_extraction(&extraction, &span).as_uuid()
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
    let text = fingerprint(b"text", "plain/1");
    assert_ne!(
        QuoteId::derive_in_extraction(&SourceExtractionId::derive(&version_a, None, &text), &span),
        QuoteId::derive_in_extraction(&SourceExtractionId::derive(&version_b, None, &text), &span)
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
    let extraction = SourceExtractionId::derive(&version, None, &fingerprint(b"abc", "plain/1"));
    let quote = QuoteId::derive_in_extraction(&extraction, &NormalizedSpan::new(3, 9).unwrap());
    assert_eq!(version.to_string(), "cc976eab-cb53-56d8-a9b0-4dad409b3a3a");
    assert_eq!(quote.to_string(), "d6009c68-3877-5f66-9d01-57ae483152ec");
}

#[test]
fn claim_ids_are_random_and_a_disagreement_id_follows_from_its_claims() {
    assert_ne!(ClaimId::new_random(), ClaimId::new_random());
    let (a, b, c) = (
        ClaimId::new_random(),
        ClaimId::new_random(),
        ClaimId::new_random(),
    );
    assert_eq!(DisagreementId::between(a, b), DisagreementId::between(b, a));
    assert_ne!(DisagreementId::between(a, b), DisagreementId::between(a, c));
}

#[test]
fn expert_wiki_and_page_derivations_are_pinned_to_fixed_vectors() {
    // Persisted ids must never change between releases. The values were computed by an
    // independent implementation of the derivation, which also reproduces the vectors above.
    let expert = derive_expert_id("Physik");
    let wiki = derive_wiki_id(expert);
    assert_eq!(expert.to_string(), "2a72d56e-c58a-5a68-801e-3fc12d3390d8");
    assert_eq!(wiki.to_string(), "0595731a-255a-502e-ae3b-d66060bc09d9");
    assert_eq!(
        PageId::derive(wiki, "Pendel").to_string(),
        "490f9910-df89-52f2-99f2-dafb999db28a"
    );
    assert_eq!(
        PageId::derive(wiki, "Größe").to_string(),
        "be403b91-1645-5c29-94f6-1e6dcb9f6f84"
    );
}

#[test]
fn expert_and_page_ids_derive_from_the_trimmed_name_and_title() {
    let expert = derive_expert_id("Physik");
    assert_eq!(derive_expert_id("  Physik\t"), expert);
    assert_ne!(derive_expert_id("physik"), expert);
    let wiki = derive_wiki_id(expert);
    assert_eq!(
        PageId::derive(wiki, " Pendel "),
        PageId::derive(wiki, "Pendel")
    );
    assert_ne!(
        PageId::derive(wiki, "pendel"),
        PageId::derive(wiki, "Pendel")
    );
}

#[test]
fn a_page_id_depends_on_its_wiki_and_title_and_each_kind_has_its_own_namespace() {
    let wiki = derive_wiki_id(derive_expert_id("Physik"));
    let other_wiki = derive_wiki_id(derive_expert_id("Chemie"));
    assert_ne!(
        PageId::derive(wiki, "Pendel"),
        PageId::derive(other_wiki, "Pendel")
    );
    assert_ne!(
        PageId::derive(wiki, "Pendel"),
        PageId::derive(wiki, "Masse")
    );
    // The same bytes under another kind give another id.
    let expert = derive_expert_id("Physik");
    assert_ne!(derive_wiki_id(expert), expert);
    assert_ne!(
        derive_expert_id("Pendel"),
        PageId::derive(wiki, "Pendel").as_uuid()
    );
}

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn fingerprint(text: &[u8], extractor: &str) -> ExtractionFingerprint {
    ExtractionFingerprint::new(BlobId::of(text), extractor, "quote-normalize/1").unwrap()
}

fn path(value: &str) -> RepositoryPath {
    RepositoryPath::parse(value).unwrap()
}

#[test]
fn a_repository_version_hash_derives_from_its_locator_and_exact_commit() {
    let a = BlobId::of_repository_commit("https://Example.org/repo.git/", COMMIT).unwrap();
    let b = BlobId::of_repository_commit("https://example.org/repo.git", COMMIT).unwrap();
    assert_eq!(
        a, b,
        "equal commits of one repository give equal hashes in every wiki"
    );
    let other_commit = "1123456789abcdef0123456789abcdef01234567";
    assert_ne!(
        a,
        BlobId::of_repository_commit("https://example.org/repo.git", other_commit).unwrap()
    );
    assert_ne!(
        a,
        BlobId::of_repository_commit("https://example.org/other.git", COMMIT).unwrap()
    );
    let sha256_commit = "ab".repeat(32);
    assert!(BlobId::of_repository_commit("https://example.org/repo.git", &sha256_commit).is_ok());
}

#[test]
fn a_repository_version_needs_an_exact_commit_and_a_plain_locator() {
    for commit in [
        "main",
        "0123456",
        &COMMIT.to_uppercase(),
        &format!("{COMMIT}0"),
    ] {
        assert!(
            BlobId::of_repository_commit("https://example.org/repo", commit).is_err(),
            "{commit}"
        );
    }
    assert!(BlobId::of_repository_commit("", COMMIT).is_err());
    assert!(BlobId::of_repository_commit("https://example.org/a\ncommit x", COMMIT).is_err());
}

#[test]
fn a_repository_path_is_relative_and_plain() {
    assert_eq!(path("src/lib.rs").as_str(), "src/lib.rs");
    for bad in [
        "",
        "/etc/passwd",
        "src//lib.rs",
        "src/",
        "./lib.rs",
        "a/../b",
        "a\\b",
        "a\0b",
    ] {
        assert!(RepositoryPath::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn an_extraction_fingerprint_needs_both_versions() {
    assert!(ExtractionFingerprint::new(BlobId::of(b"t"), " ", "n/1").is_err());
    assert!(ExtractionFingerprint::new(BlobId::of(b"t"), "x/1", "").is_err());
    let fingerprint = fingerprint(b"t", "x/1");
    assert_eq!(fingerprint.text_hash(), &BlobId::of(b"t"));
    assert_eq!(fingerprint.extractor_version(), "x/1");
    assert_eq!(fingerprint.normalizer_version(), "quote-normalize/1");
}

#[test]
fn two_repository_files_with_equal_offsets_give_different_quote_ids() {
    let source = SourceId::new_random();
    let archive = BlobId::of_repository_commit("https://example.org/repo", COMMIT).unwrap();
    let version = SourceVersionId::derive(&source, &archive);
    let text = fingerprint(b"same text", "git-file/1");
    let lib = SourceExtractionId::derive(&version, Some(&path("src/lib.rs")), &text);
    let main = SourceExtractionId::derive(&version, Some(&path("src/main.rs")), &text);
    assert_ne!(lib, main);
    let span = NormalizedSpan::new(4, 20).unwrap();
    assert_ne!(
        QuoteId::derive_in_extraction(&lib, &span),
        QuoteId::derive_in_extraction(&main, &span)
    );
}

#[test]
fn a_re_extraction_gets_its_own_id_and_cannot_reuse_quote_offsets() {
    let version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let old = SourceExtractionId::derive(&version, None, &fingerprint(b"old text", "pdf/1"));
    // Another extractor version, even with equal text, is another interpretation.
    let same_text = SourceExtractionId::derive(&version, None, &fingerprint(b"old text", "pdf/2"));
    let new_text = SourceExtractionId::derive(&version, None, &fingerprint(b"new text", "pdf/2"));
    let other_normalizer = SourceExtractionId::derive(
        &version,
        None,
        &ExtractionFingerprint::new(BlobId::of(b"old text"), "pdf/1", "quote-normalize/2").unwrap(),
    );
    for other in [same_text, new_text, other_normalizer] {
        assert_ne!(old, other);
    }
    let span = NormalizedSpan::new(10, 30).unwrap();
    assert_ne!(
        QuoteId::derive_in_extraction(&old, &span),
        QuoteId::derive_in_extraction(&new_text, &span)
    );
}

#[test]
fn a_document_quote_id_derives_from_its_extraction_and_span_only() {
    let version = SourceVersionId::derive(&SourceId::new_random(), &hash(1));
    let extraction = SourceExtractionId::derive(&version, None, &fingerprint(b"text", "html/1"));
    let again = SourceExtractionId::derive(&version, None, &fingerprint(b"text", "html/1"));
    assert_eq!(extraction, again);
    let span = NormalizedSpan::new(1, 9).unwrap();
    assert_eq!(
        QuoteId::derive_in_extraction(&extraction, &span),
        QuoteId::derive_in_extraction(&again, &span)
    );
    assert_ne!(
        QuoteId::derive_in_extraction(&extraction, &span),
        QuoteId::derive_in_extraction(&extraction, &NormalizedSpan::new(1, 10).unwrap())
    );
    // A document has no path; that is not the same as any repository path.
    assert_ne!(
        extraction,
        SourceExtractionId::derive(
            &version,
            Some(&path("text")),
            &fingerprint(b"text", "html/1")
        )
    );
}

#[test]
fn extraction_derivations_are_pinned_to_fixed_vectors() {
    // Persisted ids must never change between releases. The values were computed by an
    // independent implementation of the documented record and derivation.
    let source = SourceId::from_uuid(Uuid::from_u128(1));
    let repository = BlobId::of_repository_commit("https://example.org/repo", COMMIT).unwrap();
    assert_eq!(
        repository.as_str(),
        "a484acdfffe1965f82e269bd5ebe4ff432a291315130851b41d2e9e9c2f6f1e8"
    );
    let version = SourceVersionId::derive(&source, &repository);
    let fingerprint = fingerprint(b"abc", "git-file/1");
    let file = SourceExtractionId::derive(&version, Some(&path("src/lib.rs")), &fingerprint);
    let document = SourceExtractionId::derive(&version, None, &fingerprint);
    let quote = QuoteId::derive_in_extraction(&file, &NormalizedSpan::new(3, 9).unwrap());
    assert_eq!(version.to_string(), "67715d54-787a-5406-9fe5-58d3ce3a72bf");
    assert_eq!(file.to_string(), "fbbb0b90-d7d4-5292-9355-a800526ddd9e");
    assert_eq!(document.to_string(), "13b7da19-ca04-56da-bd16-67b933e81d43");
    assert_eq!(quote.to_string(), "d18c758c-3ce9-5672-b709-df7daf810744");
}
