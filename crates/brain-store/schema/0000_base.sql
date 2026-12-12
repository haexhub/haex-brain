-- 0000_base: history removal records and the conventions of every later migration.
--
-- Conventions
--   * Ids are TEXT UUIDs; timestamps are TEXT, ISO-8601 in UTC.
--   * Tables that hold device-local data end in `_no_sync`. They carry `vault_device_uuid`, a
--     foreign key to `known_devices(vault_device_uuid)`, and never synchronise. The vault owns
--     `known_devices`; the CLI host creates a stub of it (`cli_known_devices.sql`) so that these
--     files are identical in every host.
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

-- Small device-local state of this device, for example when its archive report was refreshed.
CREATE TABLE brain_device_state_no_sync (
    vault_device_uuid TEXT NOT NULL REFERENCES known_devices (vault_device_uuid),
    key               TEXT NOT NULL,
    value             TEXT NOT NULL,
    PRIMARY KEY (vault_device_uuid, key)
);
