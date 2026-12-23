-- 0006_source_merge_indexes: the uniqueness rules of 0002_sources as merge indexes. The header of
-- 0005_wiki_merge_indexes explains the rebuild.

CREATE TABLE source_version_rebuild_no_sync AS SELECT * FROM source_version;
--> statement-breakpoint
DROP TABLE source_version;
--> statement-breakpoint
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
INSERT INTO source_version SELECT * FROM source_version_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE source_version_rebuild_no_sync;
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
CREATE TABLE full_copy_rebuild_no_sync AS SELECT * FROM full_copy;
--> statement-breakpoint
DROP TABLE full_copy;
--> statement-breakpoint
CREATE TABLE full_copy (
    id                TEXT PRIMARY KEY NOT NULL,
    source_version_id TEXT NOT NULL REFERENCES source_version (id),
    original_blob     TEXT NOT NULL REFERENCES blob (sha256),
    requested_at      TEXT NOT NULL,
    made_on_device    TEXT NOT NULL CHECK (length(trim(made_on_device)) > 0)
);
--> statement-breakpoint
INSERT INTO full_copy SELECT * FROM full_copy_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE full_copy_rebuild_no_sync;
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
CREATE TRIGGER full_copy_append_only BEFORE UPDATE ON full_copy
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.original_blob IS NOT OLD.original_blob OR NEW.requested_at IS NOT OLD.requested_at
  OR NEW.made_on_device IS NOT OLD.made_on_device
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_only BEFORE DELETE ON full_copy
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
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
CREATE TABLE full_copy_extraction_rebuild_no_sync AS SELECT * FROM full_copy_extraction;
--> statement-breakpoint
DROP TABLE full_copy_extraction;
--> statement-breakpoint
CREATE TABLE full_copy_extraction (
    id                   TEXT PRIMARY KEY NOT NULL,
    source_version_id    TEXT NOT NULL REFERENCES full_copy (source_version_id),
    source_extraction_id TEXT NOT NULL REFERENCES source_extraction (id),
    text_blob            TEXT NOT NULL REFERENCES blob (sha256)
);
--> statement-breakpoint
INSERT INTO full_copy_extraction SELECT * FROM full_copy_extraction_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE full_copy_extraction_rebuild_no_sync;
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
CREATE TRIGGER full_copy_extraction_append_only BEFORE UPDATE ON full_copy_extraction
WHEN NEW.id IS NOT OLD.id OR NEW.source_version_id IS NOT OLD.source_version_id
  OR NEW.source_extraction_id IS NOT OLD.source_extraction_id
  OR NEW.text_blob IS NOT OLD.text_blob
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_only BEFORE DELETE ON full_copy_extraction
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only, only permanent removal deletes');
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
CREATE TABLE relies_on_rebuild_no_sync AS SELECT * FROM relies_on;
--> statement-breakpoint
DROP TABLE relies_on;
--> statement-breakpoint
CREATE TABLE relies_on (
    id                TEXT PRIMARY KEY NOT NULL,
    source_id         TEXT NOT NULL REFERENCES source (id),
    primary_source_id TEXT NOT NULL REFERENCES source (id),
    CHECK (source_id <> primary_source_id)
);
--> statement-breakpoint
INSERT INTO relies_on SELECT * FROM relies_on_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE relies_on_rebuild_no_sync;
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
CREATE TABLE archive_location_report_rebuild_no_sync AS SELECT * FROM archive_location_report;
--> statement-breakpoint
DROP TABLE archive_location_report;
--> statement-breakpoint
CREATE TABLE archive_location_report (
    id                TEXT PRIMARY KEY NOT NULL,
    sha256            TEXT NOT NULL REFERENCES blob (sha256),
    vault_device_uuid TEXT NOT NULL
        REFERENCES known_devices (vault_device_uuid) ON DELETE CASCADE,
    present           INTEGER NOT NULL CHECK (present IN (0, 1)),
    checked_at        TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO archive_location_report SELECT * FROM archive_location_report_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE archive_location_report_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX archive_location_report_merge ON archive_location_report (sha256, vault_device_uuid);
