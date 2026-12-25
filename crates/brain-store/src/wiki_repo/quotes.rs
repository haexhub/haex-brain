//! Quotes: verified passages of one extracted text of a source version, with their evidence
//! excerpt (FR-094), and the claims that cite them.

use std::ops::Range;

use brain_core::ids::{
    derive_claim_quote_id, ClaimId, NormalizedSpan, QuoteId, RepositoryPath, SourceExtractionId,
    SourceId, SourceVersionId,
};
use brain_core::intake::AcceptedQuote;
use brain_core::ports::Timestamp;
use brain_core::quote::{Excerpt, ExcerptCut, LineSpan};
use haex_crdt::CrdtTransaction;
use rusqlite::{params, Row};

use crate::codec::{exists, timestamp, uuid};
use crate::db::Query;
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::history_removal::{removal_marker, RemovedMarker};
use crate::source_repo::extraction;
use crate::time;

/// A quote as stored: the text exactly as in the extracted text of its source extraction, where
/// it lies, its evidence excerpt, and who verified it when. Verification is recorded, never
/// recomputed here (FR-037).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredQuote {
    pub id: QuoteId,
    pub source_version: SourceVersionId,
    pub source_extraction: SourceExtractionId,
    pub text: String,
    pub language: String,
    /// Byte range in the extracted text.
    pub archived_span: Range<usize>,
    /// Span in the normalised text, from which the id is derived.
    pub normalized_span: NormalizedSpan,
    pub excerpt: StoredExcerpt,
    /// The PDF page that holds the quote, where known.
    pub page: Option<usize>,
    /// The repository file and the lines that hold the quote.
    pub location: Option<(RepositoryPath, LineSpan)>,
    pub verified_at: Timestamp,
    pub verified_on_device: String,
    pub verifier_version: String,
}

/// The evidence excerpt as stored: the original extracted text of the excerpt, and its span in
/// the normalised text, which holds the quote's normalised span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredExcerpt {
    pub text: String,
    pub span: NormalizedSpan,
    pub cut: ExcerptCut,
}

/// What intake knows about an accepted quote beyond its verification: the extraction it was
/// verified in, its evidence excerpt and, for a PDF, its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteEvidence {
    pub quote: QuoteId,
    pub extraction: SourceExtractionId,
    pub excerpt: Excerpt,
    pub page: Option<usize>,
}

/// A quote that a claim cites: present, or permanently removed (FR-061).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteRef {
    Present(Box<StoredQuote>),
    Removed(RemovedMarker),
}

fn to_i64(value: u64, field: &'static str) -> StoreResult<i64> {
    i64::try_from(value).map_err(|_| invalid(field, "too large"))
}

/// Writes an accepted quote with its evidence. The same quote span of the same source version is
/// one row, however many claims cite it; the first verification is kept. The extraction must be
/// one of the quote's version and the one the quote was verified in, and the excerpt must hold
/// the verified span; a repository quote records its file and lines, any other quote none.
pub(crate) fn insert_accepted(
    tx: &mut CrdtTransaction<'_>,
    quote: &AcceptedQuote,
    evidence: &QuoteEvidence,
) -> StoreResult<()> {
    let version = quote.source_version.to_string();
    if !exists(
        tx,
        "SELECT 1 FROM source_version WHERE id = ?1",
        &[&version],
    )? {
        return Err(match removal_marker(tx, &version)? {
            Some(_) => StoreError::Removed {
                what: "source version",
                id: version,
            },
            None => not_found("source version", version),
        });
    }
    let stored = extraction(tx, evidence.extraction)?;
    if stored.source_version != quote.source_version {
        return Err(invalid(
            "source extraction",
            "the extraction belongs to another source version than the quote",
        ));
    }
    if evidence.extraction != quote.source_extraction {
        return Err(invalid(
            "evidence",
            "the excerpt comes from another extraction than the one the quote was verified in",
        ));
    }
    let verified = &quote.verified;
    let archived = verified.archived_span();
    let normalized = verified.normalized_span();
    let excerpt = &evidence.excerpt;
    if evidence.quote != quote.id || excerpt.quote_span() != normalized {
        return Err(invalid(
            "excerpt",
            "the excerpt is not the one of this quote",
        ));
    }
    if normalized.start() < excerpt.span().start() || normalized.end() > excerpt.span().end() {
        return Err(invalid(
            "excerpt",
            "the excerpt span does not contain the quote",
        ));
    }
    let quote_start = usize::try_from(normalized.start() - excerpt.span().start())
        .map_err(|_| invalid("excerpt", "quote offset is too large"))?;
    let quote_end = usize::try_from(normalized.end() - excerpt.span().start())
        .map_err(|_| invalid("excerpt", "quote offset is too large"))?;
    let excerpt_normalized = excerpt.text();
    if quote_end > excerpt_normalized.len()
        || !excerpt_normalized.is_char_boundary(quote_start)
        || !excerpt_normalized.is_char_boundary(quote_end)
        || excerpt_normalized.get(quote_start..quote_end) != Some(verified.normalized_text())
    {
        return Err(invalid(
            "excerpt",
            "the excerpt text does not contain the verified quote at its normalized offsets",
        ));
    }
    let lines = match (&stored.path, excerpt.lines()) {
        (Some(_), Some(lines)) => Some(lines),
        (None, None) => None,
        _ => {
            return Err(invalid(
                "excerpt",
                "a repository quote cites whole lines of its file, and only such a quote",
            ))
        }
    };
    tx.execute(
        "INSERT INTO quote (id, source_extraction_id, text, language, span_start, span_end,
                            normalized_start, normalized_end, excerpt_text, excerpt_start,
                            excerpt_end, excerpt_cut, page, path, line_start, line_end,
                            verified_at, verified_on_device, verifier_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19)
         ON CONFLICT (id) DO NOTHING",
        params![
            quote.id.to_string(),
            evidence.extraction.to_string(),
            verified.exact_text(),
            quote.language,
            to_i64(archived.start as u64, "span_start")?,
            to_i64(archived.end as u64, "span_end")?,
            to_i64(normalized.start(), "normalized_start")?,
            to_i64(normalized.end(), "normalized_end")?,
            excerpt.original_text(),
            to_i64(excerpt.span().start(), "excerpt_start")?,
            to_i64(excerpt.span().end(), "excerpt_end")?,
            excerpt.cut().as_str(),
            evidence
                .page
                .map(|page| to_i64(page as u64, "page"))
                .transpose()?,
            stored.path.as_ref().map(RepositoryPath::as_str),
            lines
                .map(|lines| to_i64(lines.first as u64, "line_start"))
                .transpose()?,
            lines
                .map(|lines| to_i64(lines.last as u64, "line_end"))
                .transpose()?,
            time::to_text(verified.verified_at()),
            verified.verified_on_device(),
            verified.verifier_version(),
        ],
    )?;
    Ok(())
}

/// Lets a claim cite a quote; citing it again changes nothing.
pub(crate) fn link_quote(
    tx: &mut CrdtTransaction<'_>,
    claim: ClaimId,
    quote: QuoteId,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO claim_quote (id, claim_id, quote_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (claim_id, quote_id) DO NOTHING",
        params![
            derive_claim_quote_id(claim, quote).to_string(),
            claim.to_string(),
            quote.to_string(),
        ],
    )?;
    Ok(())
}

fn negative(field: &'static str) -> StoreError {
    StoreError::Corrupt {
        field,
        reason: "a stored offset or number is negative".into(),
    }
}

fn count(field: &'static str, value: i64) -> StoreResult<usize> {
    usize::try_from(value).map_err(|_| negative(field))
}

fn span(field: &'static str, start: i64, end: i64) -> StoreResult<NormalizedSpan> {
    let start = u64::try_from(start).map_err(|_| negative(field))?;
    let end = u64::try_from(end).map_err(|_| negative(field))?;
    Ok(NormalizedSpan::new(start, end)?)
}

fn cut(text: &str) -> StoreResult<ExcerptCut> {
    use ExcerptCut::*;
    [Paragraph, Paragraphs, Sentences, Words, QuoteOnly, Lines]
        .into_iter()
        .find(|cut| cut.as_str() == text)
        .ok_or_else(|| StoreError::Corrupt {
            field: "excerpt_cut",
            reason: format!("{text:?} is no excerpt cut"),
        })
}

const QUOTE_COLUMNS: &str = "q.id, e.source_version_id, q.source_extraction_id, q.text,
     q.language, q.span_start, q.span_end, q.normalized_start, q.normalized_end, q.excerpt_text,
     q.excerpt_start, q.excerpt_end, q.excerpt_cut, q.page, q.path, q.line_start, q.line_end,
     q.verified_at, q.verified_on_device, q.verifier_version";

fn quote_from(row: &Row<'_>) -> rusqlite::Result<StoreResult<StoredQuote>> {
    let text = |index| row.get::<_, String>(index);
    let number = |index| row.get::<_, i64>(index);
    let (id, version, extraction) = (text(0)?, text(1)?, text(2)?);
    let spans = [
        number(5)?,
        number(6)?,
        number(7)?,
        number(8)?,
        number(10)?,
        number(11)?,
    ];
    let (excerpt_cut, verified_at) = (text(12)?, text(17)?);
    let page: Option<i64> = row.get(13)?;
    let path: Option<String> = row.get(14)?;
    let lines: (Option<i64>, Option<i64>) = (row.get(15)?, row.get(16)?);
    let (quote_text, language, excerpt_text) = (text(3)?, text(4)?, text(9)?);
    let (device, verifier) = (text(18)?, text(19)?);
    Ok((|| {
        let location = match (path, lines) {
            (Some(path), (Some(first), Some(last))) => Some((
                RepositoryPath::parse(&path)?,
                LineSpan {
                    first: count("line_start", first)?,
                    last: count("line_end", last)?,
                },
            )),
            (None, (None, None)) => None,
            _ => {
                return Err(StoreError::Corrupt {
                    field: "quote.path",
                    reason: "a path without its lines, or lines without a path".into(),
                })
            }
        };
        Ok(StoredQuote {
            id: QuoteId::from_uuid(uuid("quote id", &id)?),
            source_version: SourceVersionId::from_uuid(uuid("source version id", &version)?),
            source_extraction: SourceExtractionId::from_uuid(uuid(
                "source extraction id",
                &extraction,
            )?),
            text: quote_text,
            language,
            archived_span: count("span_start", spans[0])?..count("span_end", spans[1])?,
            normalized_span: span("normalized span", spans[2], spans[3])?,
            excerpt: StoredExcerpt {
                text: excerpt_text,
                span: span("excerpt span", spans[4], spans[5])?,
                cut: cut(&excerpt_cut)?,
            },
            page: page.map(|page| count("page", page)).transpose()?,
            location,
            verified_at: timestamp("verified_at", &verified_at)?,
            verified_on_device: device,
            verifier_version: verifier,
        })
    })())
}

/// The quote `id`, if it is stored.
fn read_quote(db: &mut impl Query, id: &str) -> StoreResult<Option<StoredQuote>> {
    db.query_row(
        &format!(
            "SELECT {QUOTE_COLUMNS} FROM quote q
             JOIN source_extraction e ON e.id = q.source_extraction_id
             WHERE q.id = ?1"
        ),
        &[&id],
        quote_from,
    )?
    .transpose()
}

/// The quotes taken from any version of `source`, by quote id; a removed quote is not stored and
/// so not returned.
pub fn quotes_of_source(db: &mut impl Query, source: SourceId) -> StoreResult<Vec<StoredQuote>> {
    db.query_map(
        &format!(
            "SELECT {QUOTE_COLUMNS} FROM quote q
             JOIN source_extraction e ON e.id = q.source_extraction_id
             JOIN source_version v ON v.id = e.source_version_id
             WHERE v.source_id = ?1 ORDER BY q.id"
        ),
        &[&source.to_string()],
        quote_from,
    )?
    .into_iter()
    .collect()
}

/// A reference to the quote `id`: present, removed, or `None` where it was never stored. A quote
/// another device took from a version while this one removed that version arrives after the
/// removal, without a marker of its own, until the host next applies the pending removals; it
/// reads "removed" with the marker of its version or extraction.
pub(crate) fn quote_ref(db: &mut impl Query, id: &str) -> StoreResult<Option<QuoteRef>> {
    if let Some(quote) = read_quote(db, id)? {
        // The other device may have extracted the version anew, which has no marker either.
        let of_version = removal_marker(db, &quote.source_version.to_string())?;
        return Ok(Some(match of_version {
            Some(marker) => QuoteRef::Removed(marker),
            None => QuoteRef::Present(Box::new(quote)),
        }));
    }
    if let Some(marker) = removal_marker(db, id)? {
        return Ok(Some(QuoteRef::Removed(marker)));
    }
    let extraction: Option<String> = db.query_row(
        "SELECT source_extraction_id FROM quote WHERE id = ?1",
        &[&id],
        |row| row.get(0),
    )?;
    Ok(match extraction {
        Some(extraction) => removal_marker(db, &extraction)?.map(QuoteRef::Removed),
        None => None,
    })
}

/// The quotes a claim cites, by quote id. A quote that was permanently removed is returned as
/// [`QuoteRef::Removed`] with its marker, so the reference reads "removed" instead of breaking.
pub fn quotes_of_claim(db: &mut impl Query, claim: ClaimId) -> StoreResult<Vec<QuoteRef>> {
    let ids = db.query_map(
        "SELECT quote_id FROM claim_quote WHERE claim_id = ?1 ORDER BY quote_id",
        &[&claim.to_string()],
        |row| row.get::<_, String>(0),
    )?;
    ids.iter()
        .map(|id| {
            quote_ref(db, id)?.ok_or_else(|| StoreError::Corrupt {
                field: "claim_quote.quote_id",
                reason: format!("{id} is neither stored nor recorded as removed"),
            })
        })
        .collect()
}
