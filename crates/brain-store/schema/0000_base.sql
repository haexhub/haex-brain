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
--   * A synchronised table is keyed by one `id` column that is no foreign key (haex-crdt). A
--     table whose rows are identified by other columns derives `id` from them (`brain_core::ids`,
--     the table name as kind), so every device gives the same row the same id; those columns
--     stay `NOT NULL` and `UNIQUE` together.
--   * haex-crdt runs a migration one statement at a time: a breakpoint marker line follows every
--     statement but the last (the marker itself appears nowhere else, not even in a comment). It
--     parses every CREATE TABLE, so a hex check reads `glob('*[^0-9a-f]*', x) = 0`: its parser
--     knows no GLOB operator.
--   * Numbers of migration files follow build order and are final once merged.

-- Permanent removal of content (FR-061). The row stays so that references show "removed".
CREATE TABLE removed_content (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL,
    removed_at TEXT NOT NULL,
    reason     TEXT NOT NULL
);
--> statement-breakpoint
-- Hashes of archived bytes that were removed together with their source-version rows, so that
-- every device can delete its local file. Hashes only, never file contents.
CREATE TABLE removed_content_blob (
    id                 TEXT PRIMARY KEY NOT NULL,
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id),
    sha256             TEXT NOT NULL
        CHECK (length(sha256) = 64 AND glob('*[^0-9a-f]*', sha256) = 0)
);
--> statement-breakpoint
CREATE UNIQUE INDEX removed_content_blob_merge ON removed_content_blob (removed_content_id, sha256);
