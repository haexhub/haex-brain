-- 0011_model_records: what a model answered and which model it was (FR-043, FR-083; data-model.md,
-- ModelRecord and ModelIdentity).
--
-- Rules enforced here
--   * The `id` of a model identity is derived from its other columns (`brain_core::model_identity`),
--     so every device gives the same model the same row.
--   * Neither row ever changes: a replay serves the stored output instead of calling the model.
--   * Of the input only its fingerprint is kept, never the text of a source.
--   * Nothing is deleted.

CREATE TABLE model_identity (
    id                  TEXT PRIMARY KEY NOT NULL,
    name                TEXT NOT NULL CHECK (length(trim(name)) > 0),
    version             TEXT NOT NULL CHECK (length(trim(version)) > 0),
    adapter_name        TEXT NOT NULL,
    adapter_version     TEXT NOT NULL,
    weights_fingerprint TEXT NOT NULL,
    settings_hash       TEXT NOT NULL
);
--> statement-breakpoint
CREATE TRIGGER model_identity_append_only BEFORE UPDATE ON model_identity
WHEN NEW.id IS NOT OLD.id OR NEW.name IS NOT OLD.name OR NEW.version IS NOT OLD.version
  OR NEW.adapter_name IS NOT OLD.adapter_name OR NEW.adapter_version IS NOT OLD.adapter_version
  OR NEW.weights_fingerprint IS NOT OLD.weights_fingerprint
  OR NEW.settings_hash IS NOT OLD.settings_hash
BEGIN
    SELECT RAISE(ABORT, 'model_identity: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER model_identity_never_deleted BEFORE DELETE ON model_identity
BEGIN
    SELECT RAISE(ABORT, 'model_identity: no routine deletion, history is append-only');
END;
--> statement-breakpoint
-- One per model call. The actor is the one the call was made for.
CREATE TABLE model_record (
    id                TEXT PRIMARY KEY NOT NULL,
    actor_kind        TEXT NOT NULL CHECK (actor_kind IN ('user', 'assistant', 'agent')),
    actor_ref         TEXT,
    actor_level       TEXT CHECK (actor_level IN ('off', 'read', 'read_propose')),
    purpose           TEXT NOT NULL CHECK (length(trim(purpose)) > 0),
    model_identity_id TEXT NOT NULL REFERENCES model_identity (id),
    settings          TEXT NOT NULL,
    input_fingerprint TEXT NOT NULL CHECK (length(input_fingerprint) = 64),
    output            TEXT NOT NULL,
    at                TEXT NOT NULL,
    CHECK (
        (actor_kind = 'user' AND actor_ref IS NULL AND actor_level IS NULL)
        OR (actor_kind = 'assistant' AND actor_ref IS NOT NULL AND actor_level IS NULL)
        OR (actor_kind = 'agent' AND actor_ref IS NOT NULL AND actor_level IS NOT NULL)
    )
);
--> statement-breakpoint
CREATE TRIGGER model_record_append_only BEFORE UPDATE ON model_record
WHEN NEW.id IS NOT OLD.id OR NEW.actor_kind IS NOT OLD.actor_kind
  OR NEW.actor_ref IS NOT OLD.actor_ref OR NEW.actor_level IS NOT OLD.actor_level
  OR NEW.purpose IS NOT OLD.purpose OR NEW.model_identity_id IS NOT OLD.model_identity_id
  OR NEW.settings IS NOT OLD.settings OR NEW.input_fingerprint IS NOT OLD.input_fingerprint
  OR NEW.output IS NOT OLD.output OR NEW.at IS NOT OLD.at
BEGIN
    SELECT RAISE(ABORT, 'model_record: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER model_record_never_deleted BEFORE DELETE ON model_record
BEGIN
    SELECT RAISE(ABORT, 'model_record: no routine deletion, history is append-only');
END;
