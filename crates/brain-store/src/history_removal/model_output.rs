//! What a model answered goes with the content it was made from (FR-061): the output can repeat
//! that content. The record stays without its output, so what names it reads "removed". What was
//! taken from the output goes too: renderings, and the explanation of a disagreement.

use haex_crdt::CrdtTransaction;

use super::{insert_marker_once, OwnerRemoval, RemovedKind, RemovedMarker};
use crate::error::StoreResult;

/// Removes the outputs of every model call that was given the content `content_id`.
pub(super) fn remove_outputs_made_from(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    content_id: &str,
) -> StoreResult<Vec<RemovedMarker>> {
    let records = tx.query_map(
        "SELECT model_record_id FROM model_record_input WHERE content_id = ?1
         ORDER BY model_record_id",
        &[&content_id],
        |row| row.get::<_, String>(0),
    )?;
    let mut removed = Vec::new();
    for record in &records {
        removed.extend(remove_output(tx, request, record)?);
    }
    Ok(removed)
}

/// Empties the output of `record` and the explanations from it, and deletes its renderings.
pub(super) fn remove_output(
    tx: &mut CrdtTransaction<'_>,
    request: &OwnerRemoval<'_>,
    record: &str,
) -> StoreResult<Option<RemovedMarker>> {
    let marker = insert_marker_once(tx, request, record, RemovedKind::ModelRecord)?;
    tx.execute(
        "DELETE FROM rendering WHERE model_record_id = ?1",
        &[&record],
    )?;
    tx.execute(
        "UPDATE model_record SET output = '' WHERE id = ?1 AND output <> ''",
        &[&record],
    )?;
    tx.execute(
        "UPDATE disagreement SET explanation = ''
         WHERE model_record_id = ?1 AND explanation <> ''",
        &[&record],
    )?;
    Ok(marker)
}
