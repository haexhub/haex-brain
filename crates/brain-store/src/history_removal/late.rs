//! Rows that arrive after their source version was removed. A device that did not know of the
//! removal yet can cite the version, extract it again, copy it, propose from it or give it to a
//! model; its rows then reach the others by synchronisation, behind the removal that would have
//! deleted them. They are removed here as the removal itself would have done, under its reason and time, so that every
//! device that does it writes the same records.

use haex_crdt::CrdtTransaction;

use super::{
    insert_marker_once, model_output::remove_output, removal_marker, remove_version_rows,
    scrub_proposal_payload, OwnerRemoval, RemovedKind,
};
use crate::codec::from_json;
use crate::db::{Query, Transactions};
use crate::error::StoreResult;
use crate::wiki_repo::drafts_of_removed_revisions;
use brain_core::actor::Actor;

/// The removed versions that have rows again. A device that fetched the same version by itself,
/// later than the removal and before it knew of it, brings the row of the version back too.
const VERSIONS_WITH_ROWS: &str = "
    SELECT removed.id FROM removed_content removed WHERE removed.kind = 'source_version' AND (
        EXISTS (SELECT 1 FROM source_version v WHERE v.id = removed.id)
     OR EXISTS (SELECT 1 FROM source_extraction e WHERE e.source_version_id = removed.id)
     OR EXISTS (SELECT 1 FROM full_copy c WHERE c.source_version_id = removed.id)
     OR EXISTS (SELECT 1 FROM full_copy_extraction c WHERE c.source_version_id = removed.id))
    ORDER BY removed.id";

/// The quotes of removed extractions, whose rows are gone and name no version any more.
const QUOTES_OF_REMOVED_EXTRACTIONS: &str = "
    SELECT q.id, q.source_extraction_id FROM quote q
    JOIN removed_content removed ON removed.id = q.source_extraction_id
     AND removed.kind = 'source_extraction'
    ORDER BY q.id";

const RENDERINGS_OF_REMOVED_REVISIONS: &str = "
    SELECT r.id FROM rendering r
    JOIN removed_content removed ON removed.id = r.claim_revision_id
     AND removed.kind = 'claim_revision'
    ORDER BY r.id";

/// Each with the removed content the model was given, or with itself when it is marked already:
/// its marker can arrive before what it was given, and a rendering or an explanation later still.
const OUTPUTS_TO_REMOVE: &str = "
    SELECT i.model_record_id, removed.id FROM model_record_input i
    JOIN model_record r ON r.id = i.model_record_id
    JOIN removed_content removed ON removed.id = i.content_id AND removed.kind = i.kind
    WHERE NOT EXISTS (SELECT 1 FROM removed_content own WHERE own.id = r.id)
    UNION
    SELECT own.id, own.id FROM removed_content own WHERE own.kind = 'model_record' AND (
        EXISTS (SELECT 1 FROM model_record r WHERE r.id = own.id AND r.output <> '')
     OR EXISTS (SELECT 1 FROM rendering WHERE rendering.model_record_id = own.id)
     OR EXISTS (SELECT 1 FROM disagreement d WHERE d.model_record_id = own.id
                AND d.explanation <> ''))
    ORDER BY 1, 2";

/// The scrubbed proposals that hold content again: another device decided on one before it knew of
/// the removal, and wrote its check results anew.
const REFILLED_PROPOSALS: &str = "
    SELECT p.id, min(removal.removed_content_id) FROM proposal p
    JOIN proposal_payload_removal removal ON removal.proposal_id = p.id
    WHERE p.claim_draft <> '{}' OR p.rejection_reason <> 'removed'
       OR json_type(p.check_results, '$.released_over') IS NOT NULL
    GROUP BY p.id ORDER BY p.id";

#[derive(Debug, Default, PartialEq, Eq)]
struct Late {
    versions: Vec<String>,
    /// Each with its extraction.
    quotes: Vec<(String, String)>,
    renderings: Vec<String>,
    /// Each with the removed version it was drawn from, or the removed revision it repeats.
    proposals: Vec<(String, String)>,
    /// Each with the removal it follows.
    outputs: Vec<(String, String)>,
}

fn find(db: &mut impl Query) -> StoreResult<Late> {
    let id = |row: &rusqlite::Row<'_>| row.get::<_, String>(0);
    let pair = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
    let mut proposals = Vec::new();
    let drafts: Vec<(String, String)> = db.query_map(
        "SELECT id, source_ref FROM proposal WHERE claim_draft <> '{}' ORDER BY id",
        &[],
        pair,
    )?;
    for (proposal, sources) in drafts {
        let sources: Vec<String> = from_json("proposal source references", &sources)?;
        for source in sources {
            let marker = removal_marker(db, &source)?;
            if marker.is_some_and(|marker| marker.kind == RemovedKind::SourceVersion.as_str()) {
                proposals.push((proposal.clone(), source));
            }
        }
    }
    proposals.extend(drafts_of_removed_revisions(db)?);
    proposals.extend(db.query_map(REFILLED_PROPOSALS, &[], pair)?);
    Ok(Late {
        versions: db.query_map(VERSIONS_WITH_ROWS, &[], id)?,
        quotes: db.query_map(QUOTES_OF_REMOVED_EXTRACTIONS, &[], pair)?,
        renderings: db.query_map(RENDERINGS_OF_REMOVED_REVISIONS, &[], id)?,
        proposals,
        outputs: db.query_map(OUTPUTS_TO_REMOVE, &[], pair)?,
    })
}

/// Removes every row that arrived behind the removal of its content. Writes nothing when there
/// is none, so it is safe to run at every start and after every synchronisation.
pub(super) fn remove_late_rows(db: &impl Transactions) -> StoreResult<()> {
    if db.read(|read| find(read))? == Late::default() {
        return Ok(());
    }
    db.write(|tx| {
        let late = find(tx)?;
        for version in &late.versions {
            as_removed(tx, version, |tx, request| {
                remove_version_rows(tx, request, version).map(|_| ())
            })?;
        }
        for (quote, extraction) in &late.quotes {
            as_removed(tx, extraction, |tx, request| {
                insert_marker_once(tx, request, quote, RemovedKind::Quote)?;
                delete_quote(tx, quote)
            })?;
        }
        for rendering in &late.renderings {
            tx.execute("DELETE FROM rendering WHERE id = ?1", &[rendering])?;
        }
        for (proposal, removed) in &late.proposals {
            scrub_proposal_payload(tx, proposal, removed)?;
        }
        for (record, content) in &late.outputs {
            as_removed(tx, content, |tx, request| {
                remove_output(tx, request, record).map(|_| ())
            })?;
        }
        Ok(())
    })
}

pub(super) fn delete_quote(tx: &mut CrdtTransaction<'_>, quote: &str) -> StoreResult<()> {
    tx.execute("DELETE FROM quote_check WHERE quote_id = ?1", &[&quote])?;
    tx.execute("DELETE FROM quote WHERE id = ?1", &[&quote])?;
    Ok(())
}

/// Runs `remove` with the reason and time of the removal of `id`, which the owner decided.
fn as_removed(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    remove: impl FnOnce(&mut CrdtTransaction<'_>, &OwnerRemoval<'_>) -> StoreResult<()>,
) -> StoreResult<()> {
    let Some(marker) = removal_marker(tx, id)? else {
        return Ok(());
    };
    let request = OwnerRemoval {
        actor: &Actor::User,
        reason: &marker.reason,
        at: marker.removed_at,
    };
    remove(tx, &request)
}
