//! Removing a source version only while it still holds what the owner's confirmation named.

use brain_core::ids::SourceVersionId;
use brain_core::ports::BlobPort;

use super::{remove_if, OwnerRemoval, RemovalOutcome, RemovalTarget};
use crate::db::Transactions;
use crate::error::StoreResult;
use crate::source_repo;

/// What a confirmation named of a source version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedVersion {
    pub quotes: u64,
    pub full_copy: bool,
}

/// [`super::remove_permanently`] for the version `id`, comparing its number of quotes and whether
/// it has a full copy with `named` in the write transaction. Nothing else is compared: a further
/// text of the full copy, for one, goes with it. `None`, with nothing written, when one of the two
/// differs by now or the version is gone.
pub fn remove_version_as_named(
    db: &impl Transactions,
    blobs: &dyn BlobPort,
    device: &str,
    request: &OwnerRemoval<'_>,
    id: SourceVersionId,
    named: NamedVersion,
) -> StoreResult<Option<RemovalOutcome>> {
    let target = RemovalTarget::SourceVersion(id);
    remove_if(db, blobs, device, request, target, |tx| {
        Ok(source_repo::version_overview(tx, id)?
            .is_some_and(|now| now.quotes == named.quotes && now.full_copy == named.full_copy))
    })
}
