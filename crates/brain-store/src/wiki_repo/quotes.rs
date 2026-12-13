//! Quotes: verified passages of archived source versions, and the claims that cite them.

use std::ops::Range;

use brain_core::ids::{ClaimId, NormalizedSpan, QuoteId, SourceVersionId};
use brain_core::intake::AcceptedQuote;
use brain_core::ports::Timestamp;
use rusqlite::{params, Connection, OptionalExtension};

use crate::codec::{exists, timestamp, uuid};
use crate::error::{not_found, StoreError, StoreResult};
use crate::history_removal::{removal_marker, RemovedMarker};
use crate::time;

/// A quote as stored: the text exactly as in the archived text of its source version, where it
/// lies, and who verified it when. Verification is recorded, never recomputed here (FR-037).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredQuote {
    pub id: QuoteId,
    pub source_version: SourceVersionId,
    pub text: String,
    pub language: String,
    /// Byte range in the archived text of the version.
    pub archived_span: Range<usize>,
    /// Span in the normalised text, from which the id is derived.
    pub normalized_span: NormalizedSpan,
    pub verified_at: Timestamp,
    pub verified_on_device: String,
    pub verifier_version: String,
}

/// A quote that a claim cites: present, or permanently removed (FR-061).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteRef {
    Present(StoredQuote),
    Removed(RemovedMarker),
}

fn to_i64(value: u64, field: &'static str) -> StoreResult<i64> {
    i64::try_from(value).map_err(|_| crate::error::invalid(field, "too large"))
}

/// Writes an accepted quote. The same quote span of the same source version is one row, however
/// many claims cite it; the first verification is kept.
pub(crate) fn insert_accepted(conn: &Connection, quote: &AcceptedQuote) -> StoreResult<()> {
    let version = quote.source_version.to_string();
    if !exists(
        conn,
        "SELECT 1 FROM source_version WHERE id = ?1",
        &[&version],
    )? {
        return Err(match removal_marker(conn, &version)? {
            Some(_) => StoreError::Removed {
                what: "source version",
                id: version,
            },
            None => not_found("source version", version),
        });
    }
    let verified = &quote.verified;
    let archived = verified.archived_span();
    let normalized = verified.normalized_span();
    conn.execute(
        "INSERT INTO quote (id, source_version_id, text, language, span_start, span_end,
                            normalized_start, normalized_end, verified_at, verified_on_device,
                            verifier_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO NOTHING",
        params![
            quote.id.to_string(),
            version,
            verified.exact_text(),
            quote.language,
            to_i64(archived.start as u64, "span_start")?,
            to_i64(archived.end as u64, "span_end")?,
            to_i64(normalized.start(), "normalized_start")?,
            to_i64(normalized.end(), "normalized_end")?,
            time::to_text(verified.verified_at()),
            verified.verified_on_device(),
            verified.verifier_version(),
        ],
    )?;
    Ok(())
}

/// Lets a claim cite a quote; citing it again changes nothing.
pub(crate) fn link_quote(conn: &Connection, claim: ClaimId, quote: QuoteId) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO claim_quote (claim_id, quote_id) VALUES (?1, ?2)
         ON CONFLICT (claim_id, quote_id) DO NOTHING",
        [claim.to_string(), quote.to_string()],
    )?;
    Ok(())
}

fn negative(field: &'static str) -> StoreError {
    StoreError::Corrupt {
        field,
        reason: "a span offset is negative".into(),
    }
}

fn offset(value: i64) -> StoreResult<usize> {
    usize::try_from(value).map_err(|_| negative("span"))
}

fn read_quote(conn: &Connection, id: &str) -> StoreResult<Option<StoredQuote>> {
    let row = conn
        .query_row(
            "SELECT source_version_id, text, language, span_start, span_end, normalized_start,
                    normalized_end, verified_at, verified_on_device, verifier_version
             FROM quote WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    [
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                    ],
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, String>(9)?,
                ))
            },
        )
        .optional()?;
    row.map(
        |(version, text, language, spans, verified_at, device, verifier)| {
            Ok(StoredQuote {
                id: QuoteId::from_uuid(uuid("quote id", id)?),
                source_version: SourceVersionId::from_uuid(uuid("source version id", &version)?),
                text,
                language,
                archived_span: offset(spans[0])?..offset(spans[1])?,
                normalized_span: NormalizedSpan::new(
                    u64::try_from(spans[2]).map_err(|_| negative("normalized_start"))?,
                    u64::try_from(spans[3]).map_err(|_| negative("normalized_end"))?,
                )?,
                verified_at: timestamp("verified_at", &verified_at)?,
                verified_on_device: device,
                verifier_version: verifier,
            })
        },
    )
    .transpose()
}

/// The quotes a claim cites, by quote id. A quote that was permanently removed is returned as
/// [`QuoteRef::Removed`] with its marker, so the reference reads "removed" instead of breaking.
pub fn quotes_of_claim(conn: &Connection, claim: ClaimId) -> StoreResult<Vec<QuoteRef>> {
    let mut stmt =
        conn.prepare("SELECT quote_id FROM claim_quote WHERE claim_id = ?1 ORDER BY quote_id")?;
    let ids = stmt
        .query_map([claim.to_string()], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    ids.iter()
        .map(|id| {
            if let Some(quote) = read_quote(conn, id)? {
                return Ok(QuoteRef::Present(quote));
            }
            match removal_marker(conn, id)? {
                Some(marker) => Ok(QuoteRef::Removed(marker)),
                None => Err(StoreError::Corrupt {
                    field: "claim_quote.quote_id",
                    reason: format!("{id} is neither stored nor recorded as removed"),
                }),
            }
        })
        .collect()
}
