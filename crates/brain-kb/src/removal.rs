//! Permanent removal from the history (FR-061): an explicit owner action, the user's alone
//! (FR-090), with a reason. The id names a source version, an earlier version of a page's text or
//! an earlier claim revision. The host
//! offers what [`removable_versions`] lists and asks for the confirmation, naming what goes,
//! before it calls [`remove_version_as_named`] (haex-vault T068a); brain asks nothing.

use brain_core::actor::Actor;
use brain_core::ids::{PageVersionId, SourceVersionId};
use brain_store::db::{Query, Transactions};
use brain_store::history_removal::{
    self, NamedVersion, OwnerRemoval, RemovalOutcome, RemovalTarget,
};
use brain_store::source_repo::{self, VersionOverview};
use brain_store::{wiki_repo, StoreError};
use uuid::Uuid;

use crate::access::require_user;
use crate::env::Env;
use crate::error::{KbError, KbResult};
use crate::json::time;

const OPERATION: &str = "remove content permanently";

/// Every stored source version with its quotes and whether it has a full copy.
pub fn removable_versions(db: &mut impl Query, actor: &Actor) -> KbResult<Vec<VersionOverview>> {
    require_user(actor, OPERATION)?;
    Ok(source_repo::version_overviews(db)?)
}

/// What `id` names: a source version, a page version, otherwise an earlier claim revision. Content that was
/// already removed is refused with the date of its removal.
pub fn removal_target(db: &mut impl Query, actor: &Actor, id: Uuid) -> KbResult<RemovalTarget> {
    require_user(actor, OPERATION)?;
    if let Some(marker) = history_removal::removal_marker(db, &id.to_string())? {
        return Err(KbError::Invalid(format!(
            "{} {id} was removed on {}",
            marker.kind,
            time(marker.removed_at)
        )));
    }
    let version = SourceVersionId::from_uuid(id);
    match source_repo::source_version(db, version) {
        Ok(_) => return Ok(RemovalTarget::SourceVersion(version)),
        Err(StoreError::NotFound { .. }) => {}
        Err(error) => return Err(error.into()),
    }
    let page_version = PageVersionId::from_uuid(id);
    match wiki_repo::page_version(db, page_version) {
        Ok(_) => Ok(RemovalTarget::PageVersion(page_version)),
        Err(StoreError::NotFound { .. }) => Ok(RemovalTarget::ClaimRevision(id)),
        Err(error) => Err(error.into()),
    }
}

/// Removes what `id` names and everything that depends on it, leaving removal markers with
/// `reason` in its place. Refused before anything is written unless the actor is the user and
/// the reason is not blank.
pub fn remove_permanently(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    id: Uuid,
    reason: &str,
) -> KbResult<RemovalOutcome> {
    require_user(actor, OPERATION)?;
    require_reason(reason)?;
    let target = db.read(|r| removal_target(r, actor, id))?;
    let request = OwnerRemoval {
        actor,
        reason,
        at: env.clock.now(),
    };
    Ok(history_removal::remove_permanently(
        db, env.blobs, env.device, &request, target,
    )?)
}

/// [`remove_permanently`] for a source version, only while it holds what the confirmation named:
/// compared in the transaction that removes. `None`, with nothing written, when it does not.
pub fn remove_version_as_named(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    id: Uuid,
    reason: &str,
    named: NamedVersion,
) -> KbResult<Option<RemovalOutcome>> {
    require_user(actor, OPERATION)?;
    require_reason(reason)?;
    let request = OwnerRemoval {
        actor,
        reason,
        at: env.clock.now(),
    };
    Ok(history_removal::remove_version_as_named(
        db,
        env.blobs,
        env.device,
        &request,
        SourceVersionId::from_uuid(id),
        named,
    )?)
}

fn require_reason(reason: &str) -> KbResult<()> {
    if reason.trim().is_empty() {
        return Err(KbError::Invalid("a removal needs a reason".into()));
    }
    Ok(())
}
