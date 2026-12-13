-- 0002_sources: sources, their archived versions, blob metadata, ratings, and where archived
-- files are held (data-model.md, "Sources and provenance").
--
-- Synchronised: source, source_version, blob, credibility_rating, relies_on,
-- archive_location_report. Device-local: blob_location_no_sync (carries `vault_device_uuid`,
-- a foreign key to `known_devices`). Archived files never synchronise by themselves (FR-093).
--
-- Source versions and ratings are append-only. A source version leaves only through permanent
-- removal (FR-061): its `removed_content` row must exist and every archived-byte hash that no
-- other version still holds must already be in `removed_content_blob`, so that other devices can
-- delete their copies after the rows are gone. Blob rows (hash and size, never contents) are
-- kept for that reason and stay valid targets of the report.

-- Content-addressed blob metadata. Identical bytes share one row, whichever source they came from.
CREATE TABLE blob (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size   INTEGER NOT NULL CHECK (size >= 0)
);

CREATE TRIGGER blob_append_only BEFORE UPDATE ON blob
BEGIN
    SELECT RAISE(ABORT, 'blob: append-only');
END;

CREATE TRIGGER blob_never_deleted BEFORE DELETE ON blob
BEGIN
    SELECT RAISE(ABORT, 'blob: append-only, the hash outlives the file');
END;

-- `publisher_id` names a publisher kept in `brain-core::package`, not in a table. The license
-- columns carry a `LicenseStatus`: `known` with all four terms, or `unknown` with none (FR-076,
-- FR-077); an unknown license is never replaced by an assumed one.
CREATE TABLE source (
    id                            TEXT PRIMARY KEY NOT NULL,
    origin_id                     TEXT NOT NULL,
    locator                       TEXT NOT NULL CHECK (length(trim(locator)) > 0),
    kind                          TEXT NOT NULL CHECK (kind IN ('primary', 'secondary')),
    type                          TEXT NOT NULL CHECK (type IN ('web', 'text_file', 'pdf', 'repository')),
    publisher_id                  TEXT,
    license_status                TEXT NOT NULL CHECK (license_status IN ('known', 'unknown')),
    license_name                  TEXT,
    license_allows_redistribution INTEGER CHECK (license_allows_redistribution IN (0, 1)),
    license_allows_quotation      INTEGER CHECK (license_allows_quotation IN (0, 1)),
    license_requires_attribution  INTEGER CHECK (license_requires_attribution IN (0, 1)),
    license_requires_share_alike  INTEGER CHECK (license_requires_share_alike IN (0, 1)),
    license_text_ref              TEXT,
    CHECK (
        (license_status = 'known'
            AND length(trim(coalesce(license_name, ''))) > 0
            AND license_allows_redistribution IS NOT NULL
            AND license_allows_quotation IS NOT NULL
            AND license_requires_attribution IS NOT NULL
            AND license_requires_share_alike IS NOT NULL)
        OR (license_status = 'unknown'
            AND license_name IS NULL
            AND license_allows_redistribution IS NULL
            AND license_allows_quotation IS NULL
            AND license_requires_attribution IS NULL
            AND license_requires_share_alike IS NULL)
    )
);
CREATE INDEX source_locator ON source (locator);

-- What a source is stays fixed; its license may be established later.
CREATE TRIGGER source_identity_fixed BEFORE UPDATE ON source
WHEN NEW.id IS NOT OLD.id OR NEW.origin_id IS NOT OLD.origin_id OR NEW.locator IS NOT OLD.locator
  OR NEW.kind IS NOT OLD.kind OR NEW.type IS NOT OLD.type
  OR NEW.publisher_id IS NOT OLD.publisher_id
BEGIN
    SELECT RAISE(ABORT, 'source: append-only identity, only the license can be established later');
END;

CREATE TRIGGER source_never_deleted BEFORE DELETE ON source
BEGIN
    SELECT RAISE(ABORT, 'source: append-only, no routine deletion');
END;

-- `id` is derived from `source_id` and `archive_hash` by `brain-core`, so the same bytes under
-- another source are another version. `archive_hash` is the hash of the archived original bytes
-- (`original_blob`); `text_blob` is the extracted text (PDFs keep both, FR-052).
-- `acquired_on_device` records provenance, not current presence, and is a label rather than a
-- reference to `known_devices`.
CREATE TABLE source_version (
    id                 TEXT PRIMARY KEY NOT NULL,
    source_id          TEXT NOT NULL REFERENCES source (id),
    archive_hash       TEXT NOT NULL REFERENCES blob (sha256),
    retrieved_at       TEXT NOT NULL,
    retrieved_from     TEXT NOT NULL,
    acquired_on_device TEXT NOT NULL CHECK (length(trim(acquired_on_device)) > 0),
    revision           TEXT,
    original_blob      TEXT NOT NULL REFERENCES blob (sha256),
    text_blob          TEXT REFERENCES blob (sha256),
    extractor_version  TEXT,
    UNIQUE (source_id, archive_hash)
);

CREATE TRIGGER source_version_not_removed BEFORE INSERT ON source_version
WHEN EXISTS (
    SELECT 1 FROM removed_content WHERE id = NEW.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: permanently removed');
END;

CREATE TRIGGER repository_version_requires_revision BEFORE INSERT ON source_version
WHEN EXISTS (SELECT 1 FROM source WHERE id = NEW.source_id AND type = 'repository')
  AND length(trim(coalesce(NEW.revision, ''))) = 0
BEGIN
    SELECT RAISE(ABORT, 'source_version: repository revision is required');
END;

CREATE INDEX source_version_source ON source_version (source_id);
CREATE INDEX source_version_archive_hash ON source_version (archive_hash);

CREATE TRIGGER source_version_append_only BEFORE UPDATE ON source_version
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.archive_hash IS NOT OLD.archive_hash OR NEW.retrieved_at IS NOT OLD.retrieved_at
  OR NEW.retrieved_from IS NOT OLD.retrieved_from
  OR NEW.acquired_on_device IS NOT OLD.acquired_on_device OR NEW.revision IS NOT OLD.revision
  OR NEW.original_blob IS NOT OLD.original_blob OR NEW.text_blob IS NOT OLD.text_blob
  OR NEW.extractor_version IS NOT OLD.extractor_version
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, a changed re-fetch is a new version');
END;

CREATE TRIGGER source_version_removal_only BEFORE DELETE ON source_version
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, only permanent removal deletes');
END;

CREATE TRIGGER source_version_removal_records_hashes BEFORE DELETE ON source_version
WHEN EXISTS (
    SELECT 1
    FROM (SELECT OLD.archive_hash AS hash
          UNION SELECT OLD.original_blob
          UNION SELECT OLD.text_blob) AS held
    WHERE hash IS NOT NULL
      AND NOT EXISTS (
          SELECT 1 FROM removed_content_blob
          WHERE removed_content_id = OLD.id AND sha256 = held.hash)
      AND NOT EXISTS (
          SELECT 1 FROM source_version other
          WHERE other.id <> OLD.id
            AND (other.archive_hash = held.hash OR other.original_blob = held.hash
                 OR other.text_blob = held.hash))
)
BEGIN
    SELECT RAISE(ABORT, 'source_version: record the archived-byte hashes in removed_content_blob before removal');
END;

-- Rating history (FR-009): every rating stays. A rule rating names its rule, a user rating none.
CREATE TABLE credibility_rating (
    id        TEXT PRIMARY KEY NOT NULL,
    source_id TEXT NOT NULL REFERENCES source (id),
    level     TEXT NOT NULL CHECK (level IN ('unrated', 'low', 'medium', 'high')),
    reasons   TEXT NOT NULL,
    set_by    TEXT NOT NULL CHECK (set_by IN ('rule', 'user')),
    rule_id   TEXT,
    at        TEXT NOT NULL,
    CHECK (
        (set_by = 'rule' AND length(trim(coalesce(rule_id, ''))) > 0)
        OR (set_by = 'user' AND rule_id IS NULL)
    )
);
CREATE INDEX credibility_rating_source ON credibility_rating (source_id);

CREATE TRIGGER credibility_rating_append_only BEFORE UPDATE ON credibility_rating
BEGIN
    SELECT RAISE(ABORT, 'credibility_rating: append-only history');
END;

CREATE TRIGGER credibility_rating_never_deleted BEFORE DELETE ON credibility_rating
BEGIN
    SELECT RAISE(ABORT, 'credibility_rating: append-only history');
END;

-- Chains of sources that repeat each other count as one for independence (FR-008).
CREATE TABLE relies_on (
    source_id         TEXT NOT NULL REFERENCES source (id),
    primary_source_id TEXT NOT NULL REFERENCES source (id),
    PRIMARY KEY (source_id, primary_source_id),
    CHECK (source_id <> primary_source_id)
);

CREATE TRIGGER relies_on_append_only BEFORE UPDATE ON relies_on
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;

CREATE TRIGGER relies_on_never_deleted BEFORE DELETE ON relies_on
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;

-- Which files this device holds. Device-local (ADR-0018): never synchronised.
CREATE TABLE blob_location_no_sync (
    sha256                  TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid       TEXT NOT NULL REFERENCES known_devices (vault_device_uuid),
    path_under_brain_folder TEXT NOT NULL
        CHECK (length(path_under_brain_folder) > 0
               AND substr(path_under_brain_folder, 1, 1) <> '/'
               AND instr(path_under_brain_folder, '..') = 0),
    present                 INTEGER NOT NULL CHECK (present IN (0, 1)),
    PRIMARY KEY (sha256, vault_device_uuid)
);

-- The last check of each device, synchronised. Only a fresh positive report identifies a
-- current holder (FR-093); freshness is judged in code against the `archive_report_max_age_days`
-- setting. The table is refreshed in place.
CREATE TABLE archive_location_report (
    sha256            TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid TEXT NOT NULL REFERENCES known_devices (vault_device_uuid),
    present           INTEGER NOT NULL CHECK (present IN (0, 1)),
    checked_at        TEXT NOT NULL,
    PRIMARY KEY (sha256, vault_device_uuid)
);
