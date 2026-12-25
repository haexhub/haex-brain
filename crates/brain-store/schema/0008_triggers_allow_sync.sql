-- 0008_triggers_allow_sync: haex-crdt's apply step gets past brain's own triggers.
--
-- haex-crdt writes the rows of another device table by table, in the order of the table names, with
-- `triggers_enabled` set to '0' in `haex_crdt_configs_no_sync`. A rule that looks at a row of
-- another table can then fail on content the other device wrote correctly: the removal marker, the
-- hash row or the parent row it asks for is part of the same sync but not applied yet, and the
-- RAISE(ABORT) refuses the whole batch. The rules of that kind therefore hold only while haex-crdt's
-- own triggers do; the device that wrote the rows has checked them. An update that scrubs removed
-- content still has to have exactly the scrubbed form, and every other rule stays in force.
-- `COALESCE(…, '1')` reads a missing setting as "enabled", as haex-crdt's triggers do.

DROP TRIGGER quote_removal_only;
--> statement-breakpoint
CREATE TRIGGER quote_removal_only BEFORE DELETE ON quote
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'quote')
)
BEGIN
    SELECT RAISE(ABORT, 'quote: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER quote_check_removal_only;
--> statement-breakpoint
CREATE TRIGGER quote_check_removal_only BEFORE DELETE ON quote_check
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.quote_id AND kind = 'quote')
)
BEGIN
    SELECT RAISE(ABORT, 'quote_check: append-only, only permanent removal of its quote deletes');
END;
--> statement-breakpoint
DROP TRIGGER structured_value_removal_only;
--> statement-breakpoint
CREATE TRIGGER structured_value_removal_only BEFORE DELETE ON structured_value
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.claim_revision_id AND kind = 'claim_revision')
)
BEGIN
    SELECT RAISE(ABORT, 'structured_value: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER rendering_removal_only;
--> statement-breakpoint
CREATE TRIGGER rendering_removal_only BEFORE DELETE ON rendering
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.claim_revision_id AND kind = 'claim_revision')
)
BEGIN
    SELECT RAISE(ABORT, 'rendering: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- A device that fetched the version by itself before it knew of the removal sends the row again.
-- Refusing it would end every later sync; `apply_pending_removals` removes it instead.
DROP TRIGGER source_version_not_removed;
--> statement-breakpoint
CREATE TRIGGER source_version_not_removed BEFORE INSERT ON source_version
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND EXISTS (
    SELECT 1 FROM removed_content WHERE id = NEW.id AND kind = 'source_version')
BEGIN
    SELECT RAISE(ABORT, 'source_version: permanently removed');
END;
--> statement-breakpoint
DROP TRIGGER source_version_removal_only;
--> statement-breakpoint
CREATE TRIGGER source_version_removal_only BEFORE DELETE ON source_version
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'source_version')
)
BEGIN
    SELECT RAISE(ABORT, 'source_version: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER source_extraction_removal_only;
--> statement-breakpoint
CREATE TRIGGER source_extraction_removal_only BEFORE DELETE ON source_extraction
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
)
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_removal_only;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_only BEFORE DELETE ON full_copy
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_extraction_removal_only;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_only BEFORE DELETE ON full_copy_extraction
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.source_version_id AND kind = 'source_version')
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_removal_records_hashes;
--> statement-breakpoint
CREATE TRIGGER full_copy_removal_records_hashes BEFORE DELETE ON full_copy
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.original_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.original_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.original_blob)
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_extraction_removal_records_hashes;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_removal_records_hashes BEFORE DELETE ON full_copy_extraction
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM removed_content_blob
    WHERE removed_content_id = OLD.source_version_id AND sha256 = OLD.text_blob)
  AND NOT EXISTS (
    SELECT 1 FROM full_copy WHERE source_version_id <> OLD.source_version_id
      AND original_blob = OLD.text_blob
    UNION ALL
    SELECT 1 FROM full_copy_extraction WHERE source_version_id <> OLD.source_version_id
      AND text_blob = OLD.text_blob)
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: record the file hashes in removed_content_blob before removal');
END;
--> statement-breakpoint
DROP TRIGGER claim_revision_append_only;
--> statement-breakpoint
CREATE TRIGGER claim_revision_append_only BEFORE UPDATE ON claim_revision
WHEN NOT (
    (NOT (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1')
        OR EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'claim_revision'))
    AND NEW.id IS OLD.id AND NEW.claim_id IS OLD.claim_id
    AND NEW.parent_revision_id IS OLD.parent_revision_id AND NEW.at IS OLD.at
    AND NEW.text IS NULL AND NEW.duplicate_key = ''
    AND NEW.author_kind = 'code' AND NEW.author_ref = 'removed' AND NEW.reason = 'removed'
)
AND (NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id
  OR NEW.parent_revision_id IS NOT OLD.parent_revision_id OR NEW.text IS NOT OLD.text
  OR NEW.duplicate_key IS NOT OLD.duplicate_key OR NEW.author_kind IS NOT OLD.author_kind
  OR NEW.author_ref IS NOT OLD.author_ref OR NEW.reason IS NOT OLD.reason OR NEW.at IS NOT OLD.at)
BEGIN
    SELECT RAISE(ABORT, 'claim_revision: append-only, except permanent content removal');
END;
--> statement-breakpoint
DROP TRIGGER page_version_append_only;
--> statement-breakpoint
CREATE TRIGGER page_version_append_only BEFORE UPDATE ON page_version
WHEN NOT (
    (NOT (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1')
        OR EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'page_version'))
    AND NEW.id IS OLD.id AND NEW.page_id IS OLD.page_id AND NEW.size IS OLD.size
    AND NEW.at IS OLD.at AND NEW.text IS NULL
    AND NEW.author_kind = 'code' AND NEW.author_ref = 'removed' AND NEW.reason = 'removed'
)
AND (NEW.id IS NOT OLD.id OR NEW.page_id IS NOT OLD.page_id OR NEW.text IS NOT OLD.text
  OR NEW.size IS NOT OLD.size OR NEW.author_kind IS NOT OLD.author_kind
  OR NEW.author_ref IS NOT OLD.author_ref OR NEW.reason IS NOT OLD.reason OR NEW.at IS NOT OLD.at)
BEGIN
    SELECT RAISE(ABORT, 'page_version: append-only, except permanent content removal');
END;
--> statement-breakpoint
DROP TRIGGER proposal_immutable_columns;
--> statement-breakpoint
CREATE TRIGGER proposal_immutable_columns BEFORE UPDATE ON proposal
WHEN NEW.id IS NOT OLD.id OR NEW.actor_kind IS NOT OLD.actor_kind
  OR NEW.actor_ref IS NOT OLD.actor_ref OR NEW.actor_level IS NOT OLD.actor_level
  OR (NEW.claim_draft IS NOT OLD.claim_draft AND NOT (
      NEW.claim_draft = '{}' AND (NOT (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1') OR EXISTS (
          SELECT 1 FROM proposal_payload_removal r WHERE r.proposal_id = OLD.id))))
  OR NEW.source_ref IS NOT OLD.source_ref
  OR NEW.proposed_at IS NOT OLD.proposed_at
BEGIN
    SELECT RAISE(ABORT, 'proposal: only the stage columns change in place');
END;
--> statement-breakpoint
DROP TRIGGER quote_names_its_extraction;
--> statement-breakpoint
CREATE TRIGGER quote_names_its_extraction BEFORE INSERT ON quote
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM source_extraction
    WHERE id = NEW.source_extraction_id AND path IS NEW.path)
)
BEGIN
    SELECT RAISE(ABORT, 'quote: unknown source extraction, or a path other than its file');
END;
--> statement-breakpoint
DROP TRIGGER source_extraction_path_for_repositories;
--> statement-breakpoint
CREATE TRIGGER source_extraction_path_for_repositories BEFORE INSERT ON source_extraction
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    (NEW.path IS NOT NULL) <> EXISTS (
    SELECT 1 FROM source_version v JOIN source s ON s.id = v.source_id
    WHERE v.id = NEW.source_version_id AND s.type = 'repository')
)
BEGIN
    SELECT RAISE(ABORT, 'source_extraction: a path names a repository file, and only that');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_holds_the_original;
--> statement-breakpoint
CREATE TRIGGER full_copy_holds_the_original BEFORE INSERT ON full_copy
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM source_version WHERE id = NEW.source_version_id
      AND archive_hash = NEW.original_blob)
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy: the original must be the bytes the version was fingerprinted from');
END;
--> statement-breakpoint
DROP TRIGGER full_copy_extraction_of_its_version;
--> statement-breakpoint
CREATE TRIGGER full_copy_extraction_of_its_version BEFORE INSERT ON full_copy_extraction
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (
    SELECT 1 FROM source_extraction
    WHERE id = NEW.source_extraction_id AND source_version_id = NEW.source_version_id)
)
BEGIN
    SELECT RAISE(ABORT, 'full_copy_extraction: the extraction belongs to another version');
END;
--> statement-breakpoint
DROP TRIGGER claim_frame_targets_frame;
--> statement-breakpoint
CREATE TRIGGER claim_frame_targets_frame BEFORE INSERT ON claim_frame
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (
    NOT EXISTS (SELECT 1 FROM page WHERE id = NEW.frame_id AND kind = 'frame')
)
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: target page is not a frame');
END;
