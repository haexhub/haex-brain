-- 0012_model_record_removal: a model output goes with the content it was made from (FR-061;
-- data-model.md, ModelRecordInput).
--
-- Rules enforced here
--   * `model_record_input` names every stored content whose text the model was given. It is no
--     foreign key: the content can be stored after the call, and goes when it is removed.
--   * The output of a record is emptied only after its own `removed_content` marker (kind
--     'model_record') exists; everything else of the record stays. A rendering made from that
--     output is deleted under the same marker.
--   * Two devices can remove the same content, or two contents of one record, before they sync. The
--     later marker wins then, so a marker is unchangeable only while haex-crdt's own triggers hold
--     (see 0008); before, the second marker would have ended every later sync.

CREATE TABLE model_record_input (
    id              TEXT PRIMARY KEY NOT NULL,
    model_record_id TEXT NOT NULL REFERENCES model_record (id),
    kind            TEXT NOT NULL CHECK (kind IN ('source_version', 'claim_revision', 'page_version')),
    content_id      TEXT NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX model_record_input_merge ON model_record_input (model_record_id, content_id);
--> statement-breakpoint
CREATE INDEX model_record_input_content ON model_record_input (content_id);
--> statement-breakpoint
CREATE TRIGGER model_record_input_append_only BEFORE UPDATE ON model_record_input
WHEN NEW.id IS NOT OLD.id OR NEW.model_record_id IS NOT OLD.model_record_id
  OR NEW.kind IS NOT OLD.kind OR NEW.content_id IS NOT OLD.content_id
BEGIN
    SELECT RAISE(ABORT, 'model_record_input: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER model_record_input_never_deleted BEFORE DELETE ON model_record_input
BEGIN
    SELECT RAISE(ABORT, 'model_record_input: no routine deletion, history is append-only');
END;
--> statement-breakpoint
CREATE INDEX rendering_model_record ON rendering (model_record_id);
--> statement-breakpoint
DROP TRIGGER model_record_append_only;
--> statement-breakpoint
CREATE TRIGGER model_record_append_only BEFORE UPDATE ON model_record
WHEN NEW.id IS NOT OLD.id OR NEW.actor_kind IS NOT OLD.actor_kind
  OR NEW.actor_ref IS NOT OLD.actor_ref OR NEW.actor_level IS NOT OLD.actor_level
  OR NEW.purpose IS NOT OLD.purpose OR NEW.model_identity_id IS NOT OLD.model_identity_id
  OR NEW.settings IS NOT OLD.settings OR NEW.input_fingerprint IS NOT OLD.input_fingerprint
  OR NEW.at IS NOT OLD.at
  OR (NEW.output IS NOT OLD.output AND NOT (
      NEW.output = '' AND (NOT (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1') OR EXISTS (
          SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'model_record'))))
BEGIN
    SELECT RAISE(ABORT, 'model_record: append-only, except permanent content removal');
END;
--> statement-breakpoint
DROP TRIGGER rendering_removal_only;
--> statement-breakpoint
CREATE TRIGGER rendering_removal_only BEFORE DELETE ON rendering
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND NOT EXISTS (
    SELECT 1 FROM removed_content
    WHERE (id = OLD.claim_revision_id AND kind = 'claim_revision')
       OR (id = OLD.model_record_id AND kind = 'model_record'))
BEGIN
    SELECT RAISE(ABORT, 'rendering: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
DROP TRIGGER removed_content_append_only;
--> statement-breakpoint
CREATE TRIGGER removed_content_append_only BEFORE UPDATE ON removed_content
WHEN NEW.id IS NOT OLD.id OR NEW.kind IS NOT OLD.kind
  OR (COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
    AND (NEW.removed_at IS NOT OLD.removed_at OR NEW.reason IS NOT OLD.reason))
BEGIN
    SELECT RAISE(ABORT, 'removed_content: append-only');
END;
