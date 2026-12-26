//! What the store checks when it writes quote evidence and quote checks (T063g, FR-053, FR-094,
//! FR-097): the extraction belongs to the quote's version, the excerpt holds the verified span,
//! a repository quote cites lines of its file, a check names what it observed, and permanent
//! removal takes the checks of a removed quote.

mod common;

use brain_core::actor::Actor;
use brain_core::ids::{BlobId, ExtractionFingerprint, RepositoryPath, SourceExtractionId};
use brain_core::intake::{Content, Proposal};
use brain_core::ports_fakes::MemoryBlobs;
use brain_core::quote::{evidence_excerpt, repository_excerpt, ExtractedText, LineSpan};
use brain_core::recheck::{CheckResult, RecordedCheck};
use brain_store::db::Transactions;
use brain_store::history_removal::{
    dangling_references, remove_permanently, resolve, OwnerRemoval, Reference, RemovalTarget,
    RemovedKind,
};
use brain_store::source_repo::{
    self, NewExtraction, NewSource, NewSourceVersion, SourceKind, SourceType,
};
use brain_store::wiki_repo::{
    self, IntakeRecord, NewQuoteCheck, QuoteEvidence, QuoteRef, StoredQuote,
};
use brain_store::StoreError;
use common::fixtures::*;
use common::{read_both, TestDb, DEVICE};

fn proposal(version: brain_core::ids::SourceVersionId) -> Proposal {
    integrated(
        version,
        draft(version, 100, Content::Structured(pendulum(0.5))),
        &[],
    )
}

fn write(test: &TestDb, proposal: &Proposal, evidence: &[QuoteEvidence]) -> Result<(), StoreError> {
    let record = IntakeRecord {
        proposal_id: uuid(1),
        revision_id: uuid(2),
        proposal,
        evidence,
        extractions: &[],
        model: Default::default(),
        at: now(),
    };
    test.write(|tx| wiki_repo::record_decision(tx, units(), &record))
        .map(|_| ())
}

fn stored(test: &TestDb) -> StoredQuote {
    match test
        .read(|db| wiki_repo::quotes_of_claim(db, claim_id(100)))
        .unwrap()
        .remove(0)
    {
        QuoteRef::Present(quote) => *quote,
        other => panic!("{other:?}"),
    }
}

/// The one extraction of `version`.
fn extraction_of(test: &TestDb, version: brain_core::ids::SourceVersionId) -> SourceExtractionId {
    test.read(|db| source_repo::extractions_of(db, version))
        .unwrap()[0]
        .id
}

fn refused(result: Result<(), StoreError>, field: &str, test: &TestDb) {
    assert!(
        matches!(&result, Err(StoreError::Invalid { field: f, .. }) if *f == field),
        "{result:?}"
    );
    assert_eq!(
        (test.rows("quote"), test.rows("claim")),
        (0, 0),
        "nothing of the decision stays"
    );
}

// ---- evidence at intake ----

#[test]
fn an_accepted_quote_without_its_evidence_is_refused() {
    let (test, version) = seeded();
    refused(write(&test, &proposal(version), &[]), "evidence", &test);
}

#[test]
fn an_excerpt_of_another_span_is_refused() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    let mut evidence = evidence(&proposal);
    let rules = &vocabulary().language("de").unwrap().sentences;
    let other = brain_core::ids::NormalizedSpan::new(0, 8).unwrap();
    evidence[0].excerpt = evidence_excerpt(&ExtractedText::new(SOURCE_TEXT), other, rules).unwrap();
    refused(write(&test, &proposal, &evidence), "excerpt", &test);
}

#[test]
fn an_excerpt_whose_text_at_the_quote_offsets_is_not_the_quote_is_refused() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    let mut evidence = evidence(&proposal);
    let rules = &vocabulary().language("de").unwrap().sentences;
    // The same quote span, cut from a text that states another mass at those offsets.
    let altered = ExtractedText::new(SOURCE_TEXT.replace("0,50 kg", "0,75 kg"));
    let span = evidence[0].excerpt.quote_span();
    evidence[0].excerpt = evidence_excerpt(&altered, span, rules).unwrap();
    let result = write(&test, &proposal, &evidence);
    assert!(
        matches!(&result, Err(StoreError::Invalid { reason, .. }) if reason.contains("offsets")),
        "{result:?}"
    );
    refused(result, "excerpt", &test);
}

#[test]
fn a_quote_ending_in_a_line_end_hyphen_is_compared_as_the_whole_text_normalizes_it() {
    // Its exact text keeps the line break, which normalized alone would end the quote in a
    // space; the whole extraction joins the hyphen to the next line instead.
    const TEXT: &str = "Vorwort. Ein Pendel mit der Masse m = 0,50 kg wird ausgelenkt-\nbar. Ende.";
    const HYPHEN_QUOTE: &str = "Ein Pendel mit der Masse m = 0,50 kg wird ausgelenkt-";
    let test = common::test_db();
    seed_wiki(&test);
    let version = add_version(
        &test,
        add_source(&test, 10, "file:notes.txt"),
        TEXT.as_bytes(),
    );
    let mut draft = draft(version, 100, Content::Structured(pendulum(0.5)));
    draft.quotes[0].text = HYPHEN_QUOTE.to_owned();
    let proposal = integrated_in(version, TEXT, draft, &[]);
    let verified = &proposal.checked().unwrap().quotes[0].verified;
    assert_ne!(
        ExtractedText::new(verified.exact_text())
            .normalized()
            .as_str(),
        verified.normalized_text()
    );
    write(&test, &proposal, &evidence_in(TEXT, &proposal)).unwrap();
    assert_eq!(stored(&test).text, format!("{HYPHEN_QUOTE}\n"));
}

#[test]
fn an_extraction_of_another_version_is_refused() {
    let (test, version) = seeded();
    let other_source = add_source(&test, 11, "file:other.txt");
    let other = add_version(&test, other_source, SOURCE_TEXT.as_bytes());
    let proposal = proposal(version);
    let mut evidence = evidence(&proposal);
    evidence[0].extraction = extraction_of(&test, other);
    refused(
        write(&test, &proposal, &evidence),
        "source extraction",
        &test,
    );
}

#[test]
fn an_excerpt_of_another_extraction_of_the_same_version_is_refused() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    let mut evidence = evidence(&proposal);
    // A re-extraction of the same version under another extractor is another extraction.
    let other = add_extraction(&test, version, "Vorwort. Ein anderer Text.");
    assert_ne!(
        other,
        proposal.checked().unwrap().quotes[0].source_extraction
    );
    evidence[0].extraction = other;
    let result = write(&test, &proposal, &evidence);
    assert!(
        matches!(&result, Err(StoreError::Invalid { reason, .. }) if reason.contains("extraction")),
        "{result:?}"
    );
    refused(result, "evidence", &test);
    assert_eq!(test.rows("proposal"), 0, "nothing of the decision stays");
}

#[test]
fn a_pdf_quote_keeps_its_page() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    let mut evidence = evidence(&proposal);
    evidence[0].page = Some(2);
    write(&test, &proposal, &evidence).unwrap();
    assert_eq!(stored(&test).page, Some(2));
}

#[test]
fn the_quotes_of_a_source_are_found_through_their_versions() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    write(&test, &proposal, &evidence(&proposal)).unwrap();
    let source = read_both!(test, |db| source_repo::source_version(db, version))
        .unwrap()
        .source_id;
    let other = add_source(&test, 9, "notes/anderes.txt");
    let quotes = read_both!(test, |db| wiki_repo::quotes_of_source(db, source)).unwrap();
    assert_eq!(quotes, [stored(&test)]);
    assert!(
        read_both!(test, |db| wiki_repo::quotes_of_source(db, other))
            .unwrap()
            .is_empty()
    );
}

// ---- repository quotes ----

const COMMIT: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f001122334";

/// A repository version whose file `notes.txt` holds `SOURCE_TEXT`, and that file's extraction.
fn repository(test: &TestDb) -> (brain_core::ids::SourceVersionId, SourceExtractionId) {
    let locator = "https://example.org/repo.git";
    let source = source_id(20);
    let fingerprint =
        brain_core::quote::extraction_fingerprint(&ExtractedText::new(SOURCE_TEXT), EXTRACTOR)
            .unwrap();
    let path = RepositoryPath::parse("notes.txt").unwrap();
    test.write(|tx| {
        source_repo::add_source(
            tx,
            &NewSource {
                id: source,
                locator,
                kind: SourceKind::Primary,
                ty: SourceType::Repository,
                publisher_id: None,
                license: &unknown_license(),
                license_text_ref: None,
                keep_full_copy: false,
            },
        )?;
        let version = source_repo::add_source_version(
            tx,
            &NewSourceVersion {
                source_id: source,
                archive_hash: BlobId::of_repository_commit(locator, COMMIT).unwrap(),
                byte_size: None,
                content_type: None,
                retrieved_at: at(1),
                retrieved_from: locator,
                acquired_on_device: DEVICE,
                revision: Some(COMMIT),
                page_count: None,
            },
        )?
        .id;
        let extraction = source_repo::add_extraction(
            tx,
            &NewExtraction {
                source_version: version,
                path: Some(&path),
                fingerprint: &fingerprint,
            },
        )?;
        Ok::<_, StoreError>((version, extraction))
    })
    .unwrap()
}

/// The proposal of [`proposal`], its quote verified in the file's `extraction`.
fn repository_proposal(
    version: brain_core::ids::SourceVersionId,
    extraction: SourceExtractionId,
) -> Proposal {
    let draft = draft(version, 100, Content::Structured(pendulum(0.5)));
    let mut proposal = check_against(version, extraction, SOURCE_TEXT, draft, &[]);
    proposal.integrate(&Actor::User, now()).unwrap();
    proposal
}

#[test]
fn a_repository_quote_records_its_file_and_lines() {
    let (test, _) = seeded();
    let (version, extraction) = repository(&test);
    let proposal = repository_proposal(version, extraction);
    let quote = &proposal.checked().unwrap().quotes[0];
    let excerpt = repository_excerpt(
        &ExtractedText::new(SOURCE_TEXT),
        quote.verified.normalized_span(),
    )
    .unwrap();
    let evidence = [QuoteEvidence {
        quote: quote.id,
        extraction,
        excerpt,
        page: None,
    }];
    write(&test, &proposal, &evidence).unwrap();
    let (path, lines) = stored(&test).location.unwrap();
    assert_eq!(
        (path.as_str(), lines),
        ("notes.txt", LineSpan { first: 1, last: 1 })
    );
}

#[test]
fn lines_belong_to_a_repository_quote_and_only_to_one() {
    let (test, _) = seeded();
    let (version, extraction) = repository(&test);
    let proposal = repository_proposal(version, extraction);
    let mut document = evidence(&proposal);
    document[0].extraction = extraction;
    refused(write(&test, &proposal, &document), "excerpt", &test);

    let (test, version) = seeded();
    let proposal = self::proposal(version);
    let mut evidence = evidence(&proposal);
    let span = proposal.checked().unwrap().quotes[0]
        .verified
        .normalized_span();
    evidence[0].excerpt = repository_excerpt(&ExtractedText::new(SOURCE_TEXT), span).unwrap();
    refused(write(&test, &proposal, &evidence), "excerpt", &test);
}

// ---- quote checks ----

fn checked(
    test: &TestDb,
    quote: &StoredQuote,
    n: u128,
    result: CheckResult,
) -> Result<(), StoreError> {
    let recorded = RecordedCheck {
        checked_at: at(5_000),
        checked_on_device: DEVICE.to_owned(),
        result,
    };
    test.write(|tx| {
        wiki_repo::add_quote_check(
            tx,
            &NewQuoteCheck {
                id: uuid(n),
                quote: quote.id,
                check: &recorded,
                verifier_version: "quote-verify/1",
            },
        )
    })
}

#[test]
fn a_changed_source_names_another_stored_version_of_the_same_source() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    write(&test, &proposal, &evidence(&proposal)).unwrap();
    let quote = stored(&test);
    let changed_bytes = b"Ein anderer Text.";
    let changed = add_version(&test, source_id(10), changed_bytes);
    let changed_extraction = extraction_of(&test, changed);
    let elsewhere = add_version(
        &test,
        add_source(&test, 11, "file:other.txt"),
        changed_bytes,
    );
    let elsewhere_extraction = extraction_of(&test, elsewhere);
    let result = |version, archive_hash, extraction| CheckResult::SourceChanged {
        version,
        archive_hash,
        extraction,
    };
    let hash = BlobId::of(changed_bytes);

    for (n, wrong, field) in [
        (
            1,
            result(elsewhere, hash.clone(), elsewhere_extraction),
            "observed version",
        ),
        (
            2,
            result(
                version,
                BlobId::of(SOURCE_TEXT.as_bytes()),
                quote.source_extraction,
            ),
            "observed version",
        ),
        (
            3,
            result(changed, BlobId::of(b"other"), changed_extraction),
            "archive hash",
        ),
        (
            4,
            result(changed, hash.clone(), quote.source_extraction),
            "observed extraction",
        ),
    ] {
        let outcome = checked(&test, &quote, n, wrong);
        assert!(
            matches!(&outcome, Err(StoreError::Invalid { field: f, .. }) if *f == field),
            "{n}: {outcome:?}"
        );
    }
    let foreign = CheckResult::Verified {
        extraction: changed_extraction,
    };
    assert!(
        checked(&test, &quote, 5, foreign).is_err(),
        "a verification reads the quote's own version"
    );
    assert_eq!(test.rows("quote_check"), 0);

    checked(&test, &quote, 6, result(changed, hash, changed_extraction)).unwrap();
    let stored = &test
        .read(|db| wiki_repo::quote_checks(db, quote.id))
        .unwrap()[0];
    assert_eq!(
        (stored.observed_version, stored.observed_extraction),
        (Some(changed), Some(changed_extraction))
    );
}

#[test]
fn a_check_needs_a_stored_quote_and_a_known_extraction() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    write(&test, &proposal, &evidence(&proposal)).unwrap();
    let quote = stored(&test);
    let unknown = SourceExtractionId::derive(
        &version,
        None,
        &ExtractionFingerprint::new(BlobId::of(b"x"), "x/1", "n/1").unwrap(),
    );
    assert!(matches!(
        checked(
            &test,
            &quote,
            1,
            CheckResult::QuoteMissing {
                extraction: unknown
            }
        ),
        Err(StoreError::NotFound {
            what: "source extraction",
            ..
        })
    ));
    let mut ghost = quote.clone();
    ghost.id = brain_core::ids::QuoteId::from_uuid(uuid(404));
    assert!(matches!(
        checked(&test, &ghost, 2, CheckResult::Unreachable),
        Err(StoreError::NotFound { what: "quote", .. })
    ));
}

// ---- permanent removal ----

fn remove(test: &TestDb, target: RemovalTarget) {
    let request = OwnerRemoval {
        actor: &Actor::User,
        reason: "wrong",
        at: at(9_000),
    };
    remove_permanently(test, &MemoryBlobs::new(), DEVICE, &request, target).unwrap();
}

#[test]
fn removing_a_version_takes_the_checks_of_its_quotes_and_leaves_what_others_observed_resolvable() {
    let (test, version) = seeded();
    let proposal = proposal(version);
    write(&test, &proposal, &evidence(&proposal)).unwrap();
    let quote = stored(&test);
    let changed_bytes = b"Ein anderer Text.";
    let changed = add_version(&test, source_id(10), changed_bytes);
    let changed_extraction = extraction_of(&test, changed);
    let observed = CheckResult::SourceChanged {
        version: changed,
        archive_hash: BlobId::of(changed_bytes),
        extraction: changed_extraction,
    };
    checked(&test, &quote, 1, observed).unwrap();

    // The observed version goes: the check stays and what it names reads "removed".
    remove(&test, RemovalTarget::SourceVersion(changed));
    assert_eq!(test.rows("quote_check"), 1);
    assert!(test.read(|db| dangling_references(db)).unwrap().is_empty());
    assert!(matches!(
        test.read(|db| resolve(
            db,
            RemovedKind::SourceExtraction,
            &changed_extraction.to_string()
        ))
        .unwrap(),
        Reference::Removed(_)
    ));

    // The quote's own version goes: its checks go with the quote.
    remove(&test, RemovalTarget::SourceVersion(version));
    assert_eq!((test.rows("quote"), test.rows("quote_check")), (0, 0));
    assert!(test.read(|db| dangling_references(db)).unwrap().is_empty());
    assert!(matches!(
        checked(&test, &quote, 2, CheckResult::Unreachable),
        Err(StoreError::Removed { what: "quote", .. })
    ));
}
