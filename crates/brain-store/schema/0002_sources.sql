-- 0002_sources: sources, the fingerprints of their versions and extracted texts, full copies
-- with their blob metadata, ratings, and where full-copy files are held (data-model.md,
-- "Sources and provenance").
--
-- Synchronised: source, source_version, source_extraction, full_copy, full_copy_extraction,
-- blob, credibility_rating, relies_on, archive_location_report. Device-local:
-- blob_location_no_sync (carries `vault_device_uuid`, a foreign key to `known_devices`). Both
-- tables that name a device delete their rows with it (`ON DELETE CASCADE`). Files of a full
-- copy never synchronise by themselves (FR-093).
--
-- A source version is a record, not a copy (FR-006): no column of this file holds fetched bytes
-- or extracted text. Only a full copy the user asked for (FR-096) stores files, through
-- `BlobPort`; its rows name them by hash.
--
-- Versions, extractions, full copies and ratings are append-only. They leave only through
-- permanent removal of their source version (FR-061): its `removed_content` row must exist and,
-- before a full-copy row goes, every file hash it holds that no other full copy still holds must
-- already be in `removed_content_blob`, so that other devices can delete their files after the
-- rows are gone. Blob rows (hash and size, never contents) are kept for that reason and stay
-- valid targets of the report.

-- Content-addressed metadata of full-copy files. Identical bytes share one row, whichever
-- source they came from.
CREATE TABLE blob (
    sha256 TEXT PRIMARY KEY NOT NULL
        CHECK (length(sha256) = 64 AND glob('*[^0-9a-f]*', sha256) = 0),
    size   INTEGER NOT NULL CHECK (size >= 0)
);
--> statement-breakpoint
CREATE TRIGGER blob_append_only BEFORE UPDATE ON blob
WHEN NEW.sha256 IS NOT OLD.sha256 OR NEW.size IS NOT OLD.size
BEGIN
    SELECT RAISE(ABORT, 'blob: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER blob_never_deleted BEFORE DELETE ON blob
BEGIN
    SELECT RAISE(ABORT, 'blob: append-only, the hash outlives the file');
END;
--> statement-breakpoint
-- `publisher_id` names a publisher kept in `brain-core::package`, not in a table. The license
-- columns carry a `LicenseStatus`: `known` with all four terms, or `unknown` with none (FR-076,
-- FR-077); an unknown license is never replaced by an assumed one. `keep_full_copy` is set only
-- by an explicit user action (FR-096); while it is set, every newly fetched version gets a full
-- copy.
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
    keep_full_copy                INTEGER NOT NULL DEFAULT 0 CHECK (keep_full_copy IN (0, 1)),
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
--> statement-breakpoint
CREATE INDEX source_locator ON source (locator);
--> statement-breakpoint
-- What a source is stays fixed; its license may be established later and its full copy may be
-- requested later.
CREATE TRIGGER source_identity_fixed BEFORE UPDATE ON source
WHEN NEW.id IS NOT OLD.id OR NEW.origin_id IS NOT OLD.origin_id OR NEW.locator IS NOT OLD.locator
  OR NEW.kind IS NOT OLD.kind OR NEW.type IS NOT OLD.type
  OR NEW.publisher_id IS NOT OLD.publisher_id
BEGIN
    SELECT RAISE(ABORT, 'source: append-only identity, only the license and the full-copy request change');
END;
--> statement-breakpoint
CREATE TRIGGER source_never_deleted BEFORE DELETE ON source
BEGIN
    SELECT RAISE(ABORT, 'source: append-only, no routine deletion');
END;
--> statement-breakpoint
-- The source fingerprint (FR-006). `id` is derived from `source_id` and `archive_hash` by
-- `brain-core`, so the same bytes under another source are another version. `archive_hash` is
-- the sha256 of the original bytes, or for a repository of a canonical record of its locator and
-- exact commit (`revision`); it names no blob. `byte_size` is required except for a repository,
-- whose version names a commit rather than bytes; `page_count` is known for some PDFs.
-- `acquired_on_device` records provenance, not current presence, and is a label rather than a
-- reference to `known_devices`.
CREATE TABLE source_version (
    id                 TEXT PRIMARY KEY NOT NULL,
    source_id          TEXT NOT NULL REFERENCES source (id),
    archive_hash       TEXT NOT NULL
        CHECK (length(archive_hash) = 64 AND glob('*[^0-9a-f]*', archive_hash) = 0),
    byte_size          INTEGER CHECK (byte_size >= 0),
    content_type       TEXT CHECK (length(trim(content_type)) > 0),
    retrieved_at       TEXT NOT NULL,
    retrieved_from     TEXT NOT NULL,
    acquired_on_device TEXT NOT NULL CHECK (length(trim(acquired_on_device)) > 0),
    revision           TEXT,
    page_count         INTEGER CHECK (page_count >= 1)
);
--> statement-breakpoint
CREATE UNIQUE INDEX source_version_merge ON source_version (source_id, archive_hash);
--> statement-breakpoint
CREATE TRIGGER source_version_not_removed BEFORE INSERT ON source_version
WHEN EXISTS (
    SELECT 1 FROM removed_content WHERE id = NEW.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: permanently removed');
END;
--> statement-breakpoint
CREATE TRIGGER repository_version_requires_revision BEFORE INSERT ON source_version
WHEN EXISTS (SELECT 1 FROM source WHERE id = NEW.source_id AND type = 'repository')
  AND length(trim(coalesce(NEW.revision, ''))) = 0
BEGIN
    SELECT RAISE(ABORT, 'source_version: repository revision is required');
END;
--> statement-breakpoint
CREATE TRIGGER document_version_requires_size BEFORE INSERT ON source_version
WHEN EXISTS (SELECT 1 FROM source WHERE id = NEW.source_id AND type <> 'repository')
  AND NEW.byte_size IS NULL
BEGIN
    SELECT RAISE(ABORT, 'source_version: the byte size is required');
END;
--> statement-breakpoint
CREATE INDEX source_version_source ON source_version (source_id);
--> statement-breakpoint
CREATE INDEX source_version_archive_hash ON source_version (archive_hash);
--> statement-breakpoint
CREATE TRIGGER source_version_append_only BEFORE UPDATE ON source_version
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.archive_hash IS NOT OLD.archive_hash OR NEW.byte_size IS NOT OLD.byte_size
  OR NEW.content_type IS NOT OLD.content_type OR NEW.retrieved_at IS NOT OLD.retrieved_at
  OR NEW.retrieved_from IS NOT OLD.retrieved_from
  OR NEW.acquired_on_device IS NOT OLD.acquired_on_device OR NEW.revision IS NOT OLD.revision
  OR NEW.page_count IS NOT OLD.page_count
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, a changed re-fetch is a new version');
END;
--> statement-breakpoint
CREATE TRIGGER source_version_removal_only BEFORE DELETE ON source_version
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- The fingerprint of one extracted text of a version (FR-006): the sha256 of its normalized
-- text and the versions of extractor and normalizer. `id` is derived from all of them and, for a
-- repository, from the file `path`, so a re-extraction under another extractor or normalizer
-- version is another extraction of the same version (FR-097). The text itself is not stored.
CREATE TABLE source_extraction (
    id                 TEXT PRIMARY KEY NOT NULL,
    source_version_id  TEXT NOT NULL REFERENCES source_version (id),
    path               TEXT CHECK (length(path) > 0),
    text_hash          TEXT NOT NULL
        CHECK (length(text_hash) = 64 AND glob('*[^0-9a-f]*', text_hash) = 0),
    extractor_version  TEXT NOT NULL CHECK (length(trim(extractor_version)) > 0),
    normalizer_version TEXT NOT NULL CHECK (length(trim(normalizer_version)) > 0)
);
--> statement-breakpoint
CREATE INDEX source_extraction_version ON source_extraction (source_version_id);
--> statement-breakpoint
-- A repository extraction is one file of the commit; any other extraction has no path.
CREATE TRIGGER source_extraction_path_for_repositories BEFORE INSERT ON source_extraction
WHEN (NEW.path IS NOT NULL) <> EXISTS (
    SELECT 1 FROM source_version v JOIN source s ON s.id = v.source_id
    WHERE v.id = NEW.source_version_id AND s.type = 'repository')
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: a path names a repository file, and only that');
END;
--> statement-breakpoint
CREATE TRIGGER source_extraction_append_only BEFORE UPDATE ON source_extraction
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.path IS NOT OLD.path OR NEW.text_hash IS NOT OLD.text_hash
  OR NEW.extractor_version IS NOT OLD.extractor_version
  OR NEW.normalizer_version IS NOT OLD.normalizer_version
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: append-only, a re-extraction is a new extraction');
END;
--> statement-breakpoint
CREATE TRIGGER source_extraction_removal_only BEFORE DELETE ON source_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- A quote names the extraction it was verified in (0001_wiki). It must exist when the quote is
-- written, and a repository quote records the extraction's file.
CREATE TRIGGER quote_names_its_extraction BEFORE INSERT ON quote
WHEN NOT EXISTS (
    SELECT 1 FROM source_extraction
    WHERE id = NEW.source_extraction_id AND path IS NEW.path)
BEGIN
    SELECT RAISE(ABORT, 'quote: unknown source extraction, or a path other than its file');
END;
--> statement-breakpoint
-- A full copy the user asked for (FR-096): the original file of one version, made on the device
-- that had the bytes. A repository version has none; its commit can be fetched again.
CREATE TABLE full_copy (
    id                TEXT PRIMARY KEY NOT NULL,
    source_version_id TEXT NOT NULL REFERENCES source_version (id),
    original_blob     TEXT NOT NULL REFERENCES blob (sha256),
    requested_at      TEXT NOT NULL,
    made_on_device    TEXT NOT NULL CHECK (length(trim(made_on_device)) > 0)
);
--> statement-breakpoint
CREATE UNIQUE INDEX full_copy_version_merge ON full_copy (source_version_id);
--> statement-breakpoint
CREATE TRIGGER full_copy_holds_the_original BEFORE INSERT ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM source_version WHERE id = NEW.source_version_id
      AND archive_hash = NEW.original_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: the original must be the bytes the version was fingerprinted from');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_not_of_a_repository BEFORE INSERT ON full_copy
WHEN EXISTS (
    SELECT 1 FROM source_version v JOIN source s ON s.id = v.source_id
    WHERE v.id = NEW.source_version_id AND s.type = 'repository')
BEGIN
    SELECT RAISE(ABORT, 'full_copy: a repository version has none, its commit can be fetched again');
END;
--> statement-breakpoint
-- The extracted texts of a full copy that differ from its original, one per extraction, so an
-- extractor or normalizer upgrade never overwrites an earlier one.
CREATE TABLE full_copy_extraction (
    id                   TEXT PRIMARY KEY NOT NULL,
    source_version_id    TEXT NOT NULL REFERENCES full_copy (source_version_id),
    source_extraction_id TEXT NOT NULL REFERENCES source_extraction (id),
    text_blob            TEXT NOT NULL REFERENCES blob (sha256)
);
--> statement-breakpoint
CREATE UNIQUE INDEX full_copy_extraction_merge ON full_copy_extraction (source_version_id, source_extraction_id);
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_of_its_version BEFORE INSERT ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM source_extraction
    WHERE id = NEW.source_extraction_id AND source_version_id = NEW.source_version_id)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: the extraction belongs to another version');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_append_only BEFORE UPDATE ON full_copy
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.original_blob IS NOT OLD.original_blob OR NEW.requested_at IS NOT OLD.requested_at
  OR NEW.made_on_device IS NOT OLD.made_on_device
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_append_only BEFORE UPDATE ON full_copy_extraction
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.source_extraction_id IS NOT OLD.source_extraction_id
  OR NEW.text_blob IS NOT OLD.text_blob
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_only BEFORE DELETE ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_only BEFORE DELETE ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- A file hash leaves with its row only once it is recorded for every device to delete, unless
-- another full copy still holds the same bytes.
CREATE TRIGGER full_copy_removal_records_hashes BEFORE DELETE ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.original_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.original_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.original_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_records_hashes BEFORE DELETE ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.text_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.text_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.text_blob)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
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
--> statement-breakpoint
CREATE INDEX credibility_rating_source ON credibility_rating (source_id);
--> statement-breakpoint
CREATE TRIGGER credibility_rating_append_only BEFORE UPDATE ON credibility_rating
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id OR NEW.level IS NOT OLD.level
  OR NEW.reasons IS NOT OLD.reasons OR NEW.set_by IS NOT OLD.set_by
  OR NEW.rule_id IS NOT OLD.rule_id OR NEW.at IS NOT OLD.at
BEGIN
    SELECT RAISE(ABORT, 'credibility_rating: append-only history');
END;
--> statement-breakpoint
CREATE TRIGGER credibility_rating_never_deleted BEFORE DELETE ON credibility_rating
BEGIN
    SELECT RAISE(ABORT, 'credibility_rating: append-only history');
END;
--> statement-breakpoint
-- Chains of sources that repeat each other count as one for independence (FR-008).
CREATE TABLE relies_on (
    id                TEXT PRIMARY KEY NOT NULL,
    source_id         TEXT NOT NULL REFERENCES source (id),
    primary_source_id TEXT NOT NULL REFERENCES source (id),
    CHECK (source_id <> primary_source_id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX relies_on_merge ON relies_on (source_id, primary_source_id);
--> statement-breakpoint
CREATE TRIGGER relies_on_append_only BEFORE UPDATE ON relies_on
WHEN NEW.id IS NOT OLD.id OR NEW.source_id IS NOT OLD.source_id
  OR NEW.primary_source_id IS NOT OLD.primary_source_id
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER relies_on_never_deleted BEFORE DELETE ON relies_on
BEGIN
    SELECT RAISE(ABORT, 'relies_on: append-only');
END;
--> statement-breakpoint
-- Which full-copy files this device holds. Device-local (ADR-0018): never synchronised, and
-- gone with its device.
CREATE TABLE blob_location_no_sync (
    sha256                  TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid       TEXT NOT NULL
        REFERENCES known_devices (vault_device_uuid) ON DELETE CASCADE,
    path_under_brain_folder TEXT NOT NULL
        CHECK (length(path_under_brain_folder) > 0
               AND substr(path_under_brain_folder, 1, 1) <> '/'
               AND instr(path_under_brain_folder, '..') = 0),
    present                 INTEGER NOT NULL CHECK (present IN (0, 1)),
    PRIMARY KEY (sha256, vault_device_uuid)
);
--> statement-breakpoint
-- The last check of each device, synchronised. Only a fresh positive report identifies a
-- current holder (FR-093); freshness is judged in code against the `archive_report_max_age_days`
-- setting. The table is refreshed in place. A device's reports go with it (ADR-0001 of
-- haex-vault, as for every synchronised per-device table): a report of a device that is no
-- longer known names no holder.
CREATE TABLE archive_location_report (
    id                TEXT PRIMARY KEY NOT NULL,
    sha256            TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid TEXT NOT NULL
        REFERENCES known_devices (vault_device_uuid) ON DELETE CASCADE,
    present           INTEGER NOT NULL CHECK (present IN (0, 1)),
    checked_at        TEXT NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX archive_location_report_merge ON archive_location_report (sha256, vault_device_uuid);
