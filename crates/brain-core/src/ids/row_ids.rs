//! Row keys of the synchronised tables whose rows other columns identify (T141l).
//!
//! haex-crdt keys every synchronised row by one column that is no foreign key, so such a table
//! carries an `id` derived from the columns that identify its rows: the table name is the kind,
//! the parts are those columns' values as stored (TEXT), in table order. Every device therefore
//! gives the same row the same id, and the id can be recomputed from the row alone.

use uuid::Uuid;

use super::{
    derive_id, BlobId, ClaimId, DisagreementId, PageId, PageVersionId, QuoteId, SourceExtractionId,
    SourceId, SourceVersionId,
};

#[cfg(test)]
#[path = "row_ids_tests.rs"]
mod row_ids_tests;

fn row_id(table: &str, key: &[&str]) -> Uuid {
    let parts: Vec<&[u8]> = key.iter().map(|value| value.as_bytes()).collect();
    derive_id(table, &parts)
}

/// `page_link (from_page, to_page)`.
pub fn derive_page_link_id(from: PageId, to: PageId) -> Uuid {
    row_id("page_link", &[&from.to_string(), &to.to_string()])
}

/// `structured_value (claim_revision_id)`.
pub fn derive_structured_value_id(claim_revision: Uuid) -> Uuid {
    row_id("structured_value", &[&claim_revision.to_string()])
}

/// `claim_quote (claim_id, quote_id)`.
pub fn derive_claim_quote_id(claim: ClaimId, quote: QuoteId) -> Uuid {
    row_id("claim_quote", &[&claim.to_string(), &quote.to_string()])
}

/// `claim_frame (claim_id, frame_id)`.
pub fn derive_claim_frame_id(claim: ClaimId, frame: PageId) -> Uuid {
    row_id("claim_frame", &[&claim.to_string(), &frame.to_string()])
}

/// `claim_derivation (claim_id, from_claim_id)`.
pub fn derive_claim_derivation_id(claim: ClaimId, from: ClaimId) -> Uuid {
    row_id("claim_derivation", &[&claim.to_string(), &from.to_string()])
}

/// `disagreement_settlement (disagreement_id)`.
pub fn derive_disagreement_settlement_id(disagreement: DisagreementId) -> Uuid {
    row_id("disagreement_settlement", &[&disagreement.to_string()])
}

/// `user_position_claim (user_position_id, claim_id)`.
pub fn derive_user_position_claim_id(position: Uuid, claim: ClaimId) -> Uuid {
    row_id(
        "user_position_claim",
        &[&position.to_string(), &claim.to_string()],
    )
}

/// `proposal_payload_removal (proposal_id, removed_content_id)`.
pub fn derive_proposal_payload_removal_id(proposal: &str, removed_content: &str) -> Uuid {
    row_id("proposal_payload_removal", &[proposal, removed_content])
}

/// `model_record_input (model_record_id, content_id)`.
pub fn derive_model_record_input_id(record: &str, content: &str) -> Uuid {
    row_id("model_record_input", &[record, content])
}

/// `removed_content_blob (removed_content_id, sha256)`.
pub fn derive_removed_content_blob_id(removed_content: &str, sha256: &BlobId) -> Uuid {
    row_id("removed_content_blob", &[removed_content, sha256.as_str()])
}

/// `full_copy (source_version_id)`.
pub fn derive_full_copy_id(version: SourceVersionId) -> Uuid {
    row_id("full_copy", &[&version.to_string()])
}

/// `full_copy_extraction (source_version_id, source_extraction_id)`.
pub fn derive_full_copy_extraction_id(
    version: SourceVersionId,
    extraction: SourceExtractionId,
) -> Uuid {
    row_id(
        "full_copy_extraction",
        &[&version.to_string(), &extraction.to_string()],
    )
}

/// `relies_on (source_id, primary_source_id)`.
pub fn derive_relies_on_id(source: SourceId, primary: SourceId) -> Uuid {
    row_id("relies_on", &[&source.to_string(), &primary.to_string()])
}

/// `archive_location_report (sha256, vault_device_uuid)`.
pub fn derive_archive_location_report_id(sha256: &BlobId, device: &str) -> Uuid {
    row_id("archive_location_report", &[sha256.as_str(), device])
}

/// `page_version_parent (version_id, parent_version_id)`.
pub fn derive_page_version_parent_id(version: PageVersionId, parent: PageVersionId) -> Uuid {
    row_id(
        "page_version_parent",
        &[&version.to_string(), &parent.to_string()],
    )
}

/// `page_version_link (version_id, to_page_id, heading, alias, embed)`; `heading` and `alias` are
/// empty when the text has none, `embed` is `0` or `1`, as stored.
pub fn derive_page_version_link_id(
    version: PageVersionId,
    to_page: PageId,
    heading: &str,
    alias: &str,
    embed: bool,
) -> Uuid {
    row_id(
        "page_version_link",
        &[
            &version.to_string(),
            &to_page.to_string(),
            heading,
            alias,
            embed_text(embed),
        ],
    )
}

/// `page_version_claim_ref (version_id, claim_id, embed)`.
pub fn derive_page_version_claim_ref_id(
    version: PageVersionId,
    claim: ClaimId,
    embed: bool,
) -> Uuid {
    row_id(
        "page_version_claim_ref",
        &[&version.to_string(), &claim.to_string(), embed_text(embed)],
    )
}

/// `page_version_tag (version_id, tag)`.
pub fn derive_page_version_tag_id(version: PageVersionId, tag: &str) -> Uuid {
    row_id("page_version_tag", &[&version.to_string(), tag])
}

/// `page_version_property (version_id, key, position)`.
pub fn derive_page_version_property_id(version: PageVersionId, key: &str, position: usize) -> Uuid {
    row_id(
        "page_version_property",
        &[&version.to_string(), key, &position.to_string()],
    )
}

fn embed_text(embed: bool) -> &'static str {
    if embed {
        "1"
    } else {
        "0"
    }
}
