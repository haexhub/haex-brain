-- 0009_free_text_position: a free-text revision says who holds it (FR-054) and since when (FR-060).
--
-- A structured value carries its holder in structured_value.position; free text had no place for
-- it, so the same words of two people looked like one claim. `position` holds the same JSON and
-- stays NULL for a structured revision and for a fact without a holder. The append-only rule of
-- 0008 is written again so that it covers the new column.

DROP TRIGGER claim_revision_append_only;
--> statement-breakpoint
ALTER TABLE claim_revision ADD COLUMN position TEXT;
--> statement-breakpoint
CREATE TRIGGER claim_revision_append_only BEFORE UPDATE ON claim_revision
WHEN NOT (
    (NOT (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1')
        OR EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'claim_revision'))
    AND NEW.id IS OLD.id AND NEW.claim_id IS OLD.claim_id
    AND NEW.parent_revision_id IS OLD.parent_revision_id AND NEW.at IS OLD.at
    AND NEW.text IS NULL AND NEW.position IS NULL AND NEW.duplicate_key = ''
    AND NEW.author_kind = 'code' AND NEW.author_ref = 'removed' AND NEW.reason = 'removed'
)
AND (NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id
  OR NEW.parent_revision_id IS NOT OLD.parent_revision_id OR NEW.text IS NOT OLD.text
  OR NEW.duplicate_key IS NOT OLD.duplicate_key OR NEW.author_kind IS NOT OLD.author_kind
  OR NEW.author_ref IS NOT OLD.author_ref OR NEW.reason IS NOT OLD.reason OR NEW.at IS NOT OLD.at
  OR NEW.position IS NOT OLD.position)
BEGIN
    SELECT RAISE(ABORT, 'claim_revision: append-only, except permanent content removal');
END;
