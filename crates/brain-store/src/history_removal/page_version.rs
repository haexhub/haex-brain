//! Removing one earlier version of a page's prose (FR-061): its text is scrubbed and the rows
//! derived from it go; the version and its parent rows stay as content-free ancestry, so a fork
//! and its merge remain readable.

use brain_core::ids::PageVersionId;
use haex_crdt::CrdtTransaction;

use super::{insert_marker, removal_marker, OwnerRemoval, RemovedKind, RemovedMarker};
use crate::codec::exists;
use crate::error::{invalid, not_found, StoreError, StoreResult};

/// The tables of the rows a version's text derived, which go with the text.
const DERIVED: [&str; 4] = [
    "page_version_link",
    "page_version_claim_ref",
    "page_version_tag",
    "page_version_property",
];

/// Refused: a version that was removed before, one that does not exist, and a head. A head is the
/// current text of its page, or one side of a conflict that a merge has not yet resolved; both
/// are what the page shows, so an earlier version is removed instead.
pub(super) fn remove_page_version(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    id: PageVersionId,
) -> StoreResult<Vec<RemovedMarker>> {
    let id_text = id.to_string();
    if removal_marker(tx, &id_text)?.is_some() {
        return Err(StoreError::Removed {
            what: "page version",
            id: id_text,
        });
    }
    if !exists(tx, "SELECT 1 FROM page_version WHERE id = ?1", &[&id_text])? {
        return Err(not_found("page version", id));
    }
    if !exists(
        tx,
        "SELECT 1 FROM page_version_parent WHERE parent_version_id = ?1",
        &[&id_text],
    )? {
        return Err(invalid(
            "target",
            "a head of a page cannot be removed: it is the current text, or one side of a \
             conflict; remove an earlier version",
        ));
    }
    let marker = insert_marker(tx, request, &id_text, RemovedKind::PageVersion)?;
    for table in DERIVED {
        tx.execute(
            &format!("DELETE FROM {table} WHERE version_id = ?1"),
            &[&id_text],
        )?;
    }
    tx.execute(
        "UPDATE page_version SET text = NULL, author_kind = 'code', author_ref = 'removed',
                                 reason = 'removed'
         WHERE id = ?1",
        &[&id_text],
    )?;
    Ok(vec![marker])
}
