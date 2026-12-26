//! Permanent removal of history (FR-061, SC-006).
//!
//! Archived source versions and earlier wiki states are kept by default and nothing here is a
//! routine deletion: [`remove_permanently`] is an explicit owner action and
//! [`apply_pending_removals`] carries a removal that was already decided out on this device.
//!
//! A removal writes its `removed_content` rows first and, for a source version, the hashes of the
//! files of its full copy in `removed_content_blob` before the full-copy rows go; the schema
//! refuses the delete otherwise. Those hashes let every device delete its own file even after a
//! snapshot resync removed the rows. References to removed content (a claim's quote, a quote's
//! extraction, what a quote check observed, a revision's parent) are logical, not foreign keys,
//! and resolve to "removed" through the marker.

mod apply;
mod late;
mod model_output;
mod page_version;

use brain_core::ids::{
    derive_proposal_payload_removal_id, derive_removed_content_blob_id, PageVersionId,
    SourceVersionId,
};
use brain_core::ports::{BlobPort, Timestamp};
use haex_crdt::CrdtTransaction;
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{exists, from_json, require_device, timestamp};
use crate::db::{Query, Transactions};
use crate::error::{invalid, not_found, StoreError, StoreResult};
use crate::time;
use crate::wiki_repo::drafts_of_removed_revisions;
use brain_core::actor::Actor;

pub use apply::{apply_pending_removals, ApplyReport};

/// The record that content was permanently removed. References to the content read as "removed".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedMarker {
    pub id: String,
    /// What was removed: `source_version`, `source_extraction`, `quote`, `claim_revision`,
    /// `page_version` or `model_record`.
    pub kind: String,
    pub removed_at: Timestamp,
    pub reason: String,
}

/// The removal record of `id`, if the content was removed.
pub fn removal_marker(db: &mut impl Query, id: &str) -> StoreResult<Option<RemovedMarker>> {
    let row = db.query_row(
        "SELECT kind, removed_at, reason FROM removed_content WHERE id = ?1",
        &[&id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    row.map(|(kind, removed_at, reason)| {
        Ok(RemovedMarker {
            id: id.to_owned(),
            kind,
            removed_at: timestamp("removed_at", &removed_at)?,
            reason,
        })
    })
    .transpose()
}

/// The kinds of content that can be removed permanently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovedKind {
    SourceVersion,
    SourceExtraction,
    Quote,
    ClaimRevision,
    PageVersion,
    /// The output of a model call; it goes with the content it was made from.
    ModelRecord,
}

impl RemovedKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SourceVersion => "source_version",
            Self::SourceExtraction => "source_extraction",
            Self::Quote => "quote",
            Self::ClaimRevision => "claim_revision",
            Self::PageVersion => "page_version",
            Self::ModelRecord => "model_record",
        }
    }

    fn table(self) -> &'static str {
        self.as_str()
    }
}

/// What a reference to some content resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    Present,
    /// Permanently removed; show it as "removed" with the marker's reason and date.
    Removed(RemovedMarker),
    /// Neither stored nor recorded as removed: a broken reference.
    Missing,
}

pub fn resolve(db: &mut impl Query, kind: RemovedKind, id: &str) -> StoreResult<Reference> {
    if let Some(marker) = removal_marker(db, id)? {
        if marker.kind == kind.as_str() {
            return Ok(Reference::Removed(marker));
        }
    }
    let sql = format!("SELECT 1 FROM {} WHERE id = ?1", kind.table());
    Ok(if exists(db, &sql, &[&id])? {
        Reference::Present
    } else {
        Reference::Missing
    })
}

/// A logical reference whose target is neither stored nor recorded as removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DanglingReference {
    pub table: &'static str,
    pub column: &'static str,
    pub id: String,
}

const REFERENCES: [(&str, &str, &str); 7] = [
    ("quote", "source_extraction_id", "source_extraction"),
    ("claim_quote", "quote_id", "quote"),
    ("quote_check", "quote_id", "quote"),
    (
        "quote_check",
        "observed_source_version_id",
        "source_version",
    ),
    (
        "quote_check",
        "observed_source_extraction_id",
        "source_extraction",
    ),
    ("claim_revision", "parent_revision_id", "claim_revision"),
    ("page_version_parent", "parent_version_id", "page_version"),
];

/// Every logical reference (the ones the schema leaves without a foreign key) that points at
/// content that is neither there nor recorded as removed. Empty on a sound database.
pub fn dangling_references(db: &mut impl Query) -> StoreResult<Vec<DanglingReference>> {
    let mut found = Vec::new();
    for (table, column, target) in REFERENCES {
        let ids = db.query_map(
            &format!(
                "SELECT DISTINCT {column} FROM {table}
                 WHERE {column} IS NOT NULL
                   AND {column} NOT IN (SELECT id FROM {target})
                   AND {column} NOT IN (SELECT id FROM removed_content)
                 ORDER BY {column}"
            ),
            &[],
            |row| row.get::<_, String>(0),
        )?;
        found.extend(
            ids.into_iter()
                .map(|id| DanglingReference { table, column, id }),
        );
    }
    Ok(found)
}

/// Content the owner can remove permanently. What is made from it names it, to go with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RemovalTarget {
    /// A source version with its extractions, quotes and quote checks and, once no other full
    /// copy holds them, the files of its full copy.
    SourceVersion(SourceVersionId),
    /// An earlier revision of a claim. The current revision cannot be removed.
    ClaimRevision(Uuid),
    /// An earlier version of a page's text. A head cannot be removed.
    PageVersion(PageVersionId),
}

impl RemovalTarget {
    pub fn kind(self) -> RemovedKind {
        match self {
            Self::SourceVersion(_) => RemovedKind::SourceVersion,
            Self::ClaimRevision(_) => RemovedKind::ClaimRevision,
            Self::PageVersion(_) => RemovedKind::PageVersion,
        }
    }

    pub fn id(self) -> Uuid {
        match self {
            Self::SourceVersion(id) => id.as_uuid(),
            Self::ClaimRevision(id) => id,
            Self::PageVersion(id) => id.as_uuid(),
        }
    }
}

/// The explicit owner action. Only the user may remove content permanently (FR-061).
#[derive(Debug, Clone)]
pub struct OwnerRemoval<'a> {
    pub actor: &'a Actor,
    pub reason: &'a str,
    pub at: Timestamp,
}

#[derive(Debug)]
pub struct RemovalOutcome {
    /// Every removal record this action wrote.
    pub removed: Vec<RemovedMarker>,
    /// What happened to the files of this device.
    pub files: ApplyReport,
}

fn insert_marker(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: &str,
    kind: RemovedKind,
) -> StoreResult<RemovedMarker> {
    tx.execute(
        "INSERT INTO removed_content (id, kind, removed_at, reason) VALUES (?1, ?2, ?3, ?4)",
        params![id, kind.as_str(), time::to_text(request.at), request.reason],
    )?;
    Ok(RemovedMarker {
        id: id.to_owned(),
        kind: kind.as_str().to_owned(),
        removed_at: request.at,
        reason: request.reason.to_owned(),
    })
}

/// Records the removal of `id` unless it is recorded: a row that came back after its removal has
/// its record already.
fn insert_marker_once(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: &str,
    kind: RemovedKind,
) -> StoreResult<Option<RemovedMarker>> {
    if removal_marker(tx, id)?.is_some() {
        return Ok(None);
    }
    insert_marker(tx, request, id, kind).map(Some)
}

/// Empties what the proposal repeats of the removed content: its draft, and the failed checks and the
/// reason of a rejection, which name words of the claim and of the quote.
fn scrub_proposal_payload(
    tx: &mut CrdtTransaction<'_>,
    proposal_id: &str,
    removed_id: &str,
) -> StoreResult<()> {
    let id = derive_proposal_payload_removal_id(proposal_id, removed_id).to_string();
    // A draft that came back after its removal has its record already.
    if !exists(
        tx,
        "SELECT 1 FROM proposal_payload_removal WHERE id = ?1",
        &[&id],
    )? {
        tx.execute(
            "INSERT INTO proposal_payload_removal (id, proposal_id, removed_content_id)
             VALUES (?1, ?2, ?3)",
            params![id, proposal_id, removed_id],
        )?;
    }
    tx.execute(
        "UPDATE proposal SET claim_draft = '{}',
                             check_results = json_remove(check_results, '$.released_over'),
                             rejection_reason = iif(rejection_reason IS NULL, NULL, 'removed')
         WHERE id = ?1",
        &[&proposal_id],
    )?;
    Ok(())
}

fn scrub_proposals_for_source(
    tx: &mut CrdtTransaction<'_>,
    removed_id: &str,
    source_id: &str,
) -> StoreResult<()> {
    let proposals = tx.query_map(
        "SELECT id, source_ref FROM proposal ORDER BY id",
        &[],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (proposal_id, source_ref) in proposals {
        let sources: Vec<String> = from_json("proposal source references", &source_ref)?;
        if sources.iter().any(|source| source == source_id) {
            scrub_proposal_payload(tx, &proposal_id, removed_id)?;
        }
    }
    Ok(())
}

/// Removes content permanently. The database changes happen in one of the host's write
/// transactions, in the order the schema demands: removal records, then the hashes of the
/// full-copy files, then the rows. Only after it committed are the files of this device deleted
/// through `blobs`, in a second write that also updates their location rows and reports, so a
/// failed database change never costs a file; a file that cannot be deleted is listed in the
/// outcome and retried by [`apply_pending_removals`].
pub fn remove_permanently(
    db: &impl Transactions,
    blobs: &dyn BlobPort,
    device: &str,
    request: &OwnerRemoval<'_>,
    target: RemovalTarget,
) -> StoreResult<RemovalOutcome> {
    if !request.actor.may_decide() {
        return Err(StoreError::NotOwner);
    }
    if request.reason.trim().is_empty() {
        return Err(invalid("reason", "a removal needs a reason"));
    }
    let (removed, hashes) = db.write(|tx| -> StoreResult<_> {
        require_device(tx, device)?;
        let (mut removed, hashes) = match target {
            RemovalTarget::SourceVersion(id) => remove_source_version(tx, request, id)?,
            RemovalTarget::ClaimRevision(id) => (remove_revision(tx, request, id)?, Vec::new()),
            RemovalTarget::PageVersion(id) => (
                page_version::remove_page_version(tx, request, id)?,
                Vec::new(),
            ),
        };
        let content = target.id().to_string();
        removed.extend(model_output::remove_outputs_made_from(
            tx, request, &content,
        )?);
        Ok((removed, hashes))
    })?;
    let files = apply::apply_hashes(db, blobs, device, request.at, &hashes)?;
    Ok(RemovalOutcome { removed, files })
}

fn remove_source_version(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: SourceVersionId,
) -> StoreResult<(Vec<RemovedMarker>, Vec<brain_core::ids::BlobId>)> {
    let id_text = id.to_string();
    if removal_marker(tx, &id_text)?.is_some() {
        return Err(StoreError::Removed {
            what: "source version",
            id: id_text,
        });
    }
    crate::source_repo::source_version(tx, id)?;
    let mut removed = vec![insert_marker(
        tx,
        request,
        &id_text,
        RemovedKind::SourceVersion,
    )?];
    scrub_proposals_for_source(tx, &id_text, &id_text)?;
    let (rows, hashes) = remove_version_rows(tx, request, &id_text)?;
    removed.extend(rows);
    Ok((removed, hashes))
}

/// Removes the version `id` with its extractions, quotes and full copy, which is recorded as
/// removed. Returns the removal records written and the hashes of the full copy's files.
fn remove_version_rows(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: &str,
) -> StoreResult<(Vec<RemovedMarker>, Vec<brain_core::ids::BlobId>)> {
    let ids = |tx: &mut CrdtTransaction<'_>, sql: &str| -> StoreResult<Vec<String>> {
        Query::query_map(tx, sql, &[&id], |row| row.get::<_, String>(0))
    };
    let extractions = ids(
        tx,
        "SELECT id FROM source_extraction WHERE source_version_id = ?1 ORDER BY id",
    )?;
    let quotes = ids(
        tx,
        "SELECT q.id FROM quote q JOIN source_extraction e ON e.id = q.source_extraction_id
         WHERE e.source_version_id = ?1 ORDER BY q.id",
    )?;
    let rows = extractions
        .iter()
        .map(|extraction| (extraction, RemovedKind::SourceExtraction))
        .chain(quotes.iter().map(|quote| (quote, RemovedKind::Quote)));
    let mut removed = Vec::new();
    for (row, kind) in rows {
        removed.extend(insert_marker_once(tx, request, row, kind)?);
    }
    let hashes = ids(
        tx,
        "SELECT original_blob FROM full_copy WHERE source_version_id = ?1
         UNION SELECT text_blob FROM full_copy_extraction WHERE source_version_id = ?1
         ORDER BY 1",
    )?
    .iter()
    .map(|hash| crate::source_repo::blob_id(hash))
    .collect::<StoreResult<Vec<_>>>()?;
    // Also for a file another full copy still holds: applying a removal keeps such a file, and
    // only this row lets a device find the file once that other copy is gone too.
    for hash in &hashes {
        let row = derive_removed_content_blob_id(id, hash).to_string();
        if !exists(
            tx,
            "SELECT 1 FROM removed_content_blob WHERE id = ?1",
            &[&row],
        )? {
            tx.execute(
                "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
                 VALUES (?1, ?2, ?3)",
                params![row, id, hash.as_str()],
            )?;
        }
    }
    for quote in &quotes {
        late::delete_quote(tx, quote)?;
    }
    for table in ["full_copy_extraction", "full_copy", "source_extraction"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE source_version_id = ?1"),
            &[&id],
        )?;
    }
    tx.execute("DELETE FROM source_version WHERE id = ?1", &[&id])?;
    Ok((removed, hashes))
}

fn remove_revision(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: Uuid,
) -> StoreResult<Vec<RemovedMarker>> {
    let id_text = id.to_string();
    if removal_marker(tx, &id_text)?.is_some() {
        return Err(StoreError::Removed {
            what: "claim revision",
            id: id_text,
        });
    }
    if !exists(
        tx,
        "SELECT 1 FROM claim_revision WHERE id = ?1",
        &[&id_text],
    )? {
        return Err(not_found("claim revision", id));
    }
    if !exists(
        tx,
        "SELECT 1 FROM claim_revision WHERE parent_revision_id = ?1",
        &[&id_text],
    )? {
        return Err(invalid(
            "target",
            "the current revision of a claim cannot be removed; remove an earlier one",
        ));
    }
    let marker = insert_marker(tx, request, &id_text, RemovedKind::ClaimRevision)?;
    for (proposal_id, removed_id) in drafts_of_removed_revisions(tx)? {
        scrub_proposal_payload(tx, &proposal_id, &removed_id)?;
    }
    tx.execute(
        "DELETE FROM structured_value WHERE claim_revision_id = ?1",
        &[&id_text],
    )?;
    tx.execute(
        "DELETE FROM rendering WHERE claim_revision_id = ?1",
        &[&id_text],
    )?;
    tx.execute(
        "UPDATE claim_revision SET text = NULL, position = NULL, duplicate_key = '',
                                   author_kind = 'code', author_ref = 'removed', reason = 'removed'
         WHERE id = ?1",
        &[&id_text],
    )?;
    Ok(vec![marker])
}
