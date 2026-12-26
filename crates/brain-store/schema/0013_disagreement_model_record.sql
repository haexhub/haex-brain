-- 0013_disagreement_model_record: the explanation of a suggested disagreement names the model
-- output it is from, and goes with that output (FR-041, FR-061; data-model.md, Disagreement).
--
-- Rules enforced here
--   * `model_record_id` is set for every disagreement a model suggested from now on, and only for
--     those. The store sees to that: a check over several columns could refuse a merged row, and an
--     earlier suggestion has none.
--   * The explanation is emptied only after the output has its `removed_content` marker; the
--     disagreement itself stays. The append-only rule of 0010 is written again for this.

ALTER TABLE disagreement ADD COLUMN model_record_id TEXT REFERENCES model_record (id);
--> statement-breakpoint
CREATE INDEX disagreement_model_record ON disagreement (model_record_id);
--> statement-breakpoint
DROP TRIGGER disagreement_append_only;
--> statement-breakpoint
CREATE TRIGGER disagreement_append_only BEFORE UPDATE ON disagreement
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (NEW.reason IS NOT OLD.reason OR NEW.certainty IS NOT OLD.certainty
  OR NEW.detector IS NOT OLD.detector OR NEW.detected_at IS NOT OLD.detected_at
  OR NEW.model_record_id IS NOT OLD.model_record_id
  OR (NEW.explanation IS NOT OLD.explanation AND NOT (
      NEW.explanation = '' AND EXISTS (
          SELECT 1 FROM removed_content
          WHERE id = OLD.model_record_id AND kind = 'model_record'))))
BEGIN
    SELECT RAISE(ABORT, 'disagreement: append-only, except permanent content removal');
END;
