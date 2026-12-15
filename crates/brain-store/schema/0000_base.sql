-- 0000_base: history removal records and the conventions of every later migration.
--
-- Conventions
--   * Ids are TEXT UUIDs; timestamps are TEXT, ISO-8601 in UTC.
--   * Tables that hold device-local data end in `_no_sync`. They carry `vault_device_uuid`, a
--     foreign key to `known_devices(vault_device_uuid)` with `ON DELETE CASCADE` (ADR-0018 of
--     haex-vault), and never synchronise. A synchronised table whose rows belong to one device
--     carries the same foreign key (ADR-0001 of haex-vault). The vault owns `known_devices`; the
--     CLI host creates a stub of it (`cli_known_devices.sql`) so that these files are identical
--     in every host.
--   * An append-only trigger names the columns it guards (`WHEN NEW.x IS NOT OLD.x OR ...`) and
--     never aborts every UPDATE: haex-crdt adds metadata columns to each synchronised table and
--     writes them in place, from its insert trigger and its apply step.
--   * Numbers of migration files follow build order and are final once merged.

-- Permanent removal of content (FR-061). The row stays so that references show "removed".
CREATE TABLE removed_content (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL,
    removed_at TEXT NOT NULL,
    reason     TEXT NOT NULL
);

-- Hashes of archived bytes that were removed together with their source-version rows, so that
-- every device can delete its local file. Hashes only, never file contents.
CREATE TABLE removed_content_blob (
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id),
    sha256             TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    PRIMARY KEY (removed_content_id, sha256)
);
