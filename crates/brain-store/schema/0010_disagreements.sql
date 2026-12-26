-- 0010_disagreements: disagreements between two claims and the user's own positions (FR-015 to
-- FR-019, FR-055; data-model.md, "Disagreements and positions").
--
-- Rules enforced here
--   * A disagreement names two claims, the smaller id first; its `id` is derived from them
--     (`brain_core::ids`), so every device gives a pair the same one, and neither ever changes.
--   * The settlement is a row of its own; a disagreement without one is open. Two devices can find
--     the same disagreement before they sync, and the later write of a row wins: a find must not
--     undo what the user settled on the other device in the meantime.
--   * Locally neither row changes. When two devices found or settled the same disagreement, the later
--     write wins, so this rule holds only while haex-crdt's own triggers do (see 0008).
--   * `decision_ref` is the trusted claim for `trust` and the user position for `own_position`. It is
--     no foreign key, and means nothing for `hold_both` or a dismissal.
--   * A user position never changes and never replaces a claim.
--   * Nothing is deleted.
--   * `brain-core` decides who settles and how; which columns belong together is its rule too, since
--     a check over several columns could refuse a merged row.

CREATE TABLE disagreement (
    id          TEXT PRIMARY KEY NOT NULL,
    claim_a     TEXT NOT NULL REFERENCES claim (id),
    claim_b     TEXT NOT NULL REFERENCES claim (id),
    reason      TEXT NOT NULL CHECK (reason IN (
        'different_values', 'opposite_statements', 'unclear', 'suggested')),
    explanation TEXT,
    certainty   TEXT NOT NULL CHECK (certainty IN ('confirmed', 'possible')),
    detector    TEXT NOT NULL CHECK (detector IN ('structured_rule', 'candidate_model')),
    detected_at TEXT NOT NULL,
    CHECK (claim_a < claim_b)
);
--> statement-breakpoint
CREATE INDEX disagreement_claim_a ON disagreement (claim_a);
--> statement-breakpoint
CREATE INDEX disagreement_claim_b ON disagreement (claim_b);
--> statement-breakpoint
CREATE TRIGGER disagreement_names_its_claims BEFORE UPDATE ON disagreement
WHEN NEW.id IS NOT OLD.id OR NEW.claim_a IS NOT OLD.claim_a OR NEW.claim_b IS NOT OLD.claim_b
BEGIN
    SELECT RAISE(ABORT, 'disagreement: its claims never change');
END;
--> statement-breakpoint
CREATE TRIGGER disagreement_append_only BEFORE UPDATE ON disagreement
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (NEW.reason IS NOT OLD.reason OR NEW.explanation IS NOT OLD.explanation
  OR NEW.certainty IS NOT OLD.certainty OR NEW.detector IS NOT OLD.detector
  OR NEW.detected_at IS NOT OLD.detected_at)
BEGIN
    SELECT RAISE(ABORT, 'disagreement: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER disagreement_never_deleted BEFORE DELETE ON disagreement
BEGIN
    SELECT RAISE(ABORT, 'disagreement: no routine deletion, history is append-only');
END;
--> statement-breakpoint
-- How the user settled a disagreement; at most one row for each.
CREATE TABLE disagreement_settlement (
    id              TEXT PRIMARY KEY NOT NULL,
    disagreement_id TEXT NOT NULL REFERENCES disagreement (id),
    status          TEXT NOT NULL CHECK (status IN ('decided', 'dismissed_as_false_alarm')),
    decision        TEXT CHECK (decision IN ('trust', 'hold_both', 'own_position')),
    decision_ref    TEXT,
    decision_reason TEXT,
    at              TEXT NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX disagreement_settlement_merge ON disagreement_settlement (disagreement_id);
--> statement-breakpoint
CREATE TRIGGER disagreement_settlement_names_its_disagreement BEFORE UPDATE
ON disagreement_settlement
WHEN NEW.id IS NOT OLD.id OR NEW.disagreement_id IS NOT OLD.disagreement_id
BEGIN
    SELECT RAISE(ABORT, 'disagreement_settlement: its disagreement never changes');
END;
--> statement-breakpoint
CREATE TRIGGER disagreement_settlement_append_only BEFORE UPDATE ON disagreement_settlement
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND (NEW.status IS NOT OLD.status OR NEW.decision IS NOT OLD.decision
  OR NEW.decision_ref IS NOT OLD.decision_ref OR NEW.decision_reason IS NOT OLD.decision_reason
  OR NEW.at IS NOT OLD.at)
BEGIN
    SELECT RAISE(ABORT, 'disagreement_settlement: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER disagreement_settlement_never_deleted BEFORE DELETE ON disagreement_settlement
BEGIN
    SELECT RAISE(ABORT, 'disagreement_settlement: no routine deletion, history is append-only');
END;
--> statement-breakpoint
CREATE TABLE user_position (
    id     TEXT PRIMARY KEY NOT NULL,
    text   TEXT NOT NULL CHECK (length(trim(text)) > 0),
    holder TEXT NOT NULL CHECK (holder = 'user'),
    at     TEXT NOT NULL
);
--> statement-breakpoint
CREATE TRIGGER user_position_append_only BEFORE UPDATE ON user_position
WHEN NEW.id IS NOT OLD.id OR NEW.text IS NOT OLD.text OR NEW.holder IS NOT OLD.holder
  OR NEW.at IS NOT OLD.at
BEGIN
    SELECT RAISE(ABORT, 'user_position: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER user_position_never_deleted BEFORE DELETE ON user_position
BEGIN
    SELECT RAISE(ABORT, 'user_position: no routine deletion, history is append-only');
END;
--> statement-breakpoint
-- The claims a user position is about.
CREATE TABLE user_position_claim (
    id               TEXT PRIMARY KEY NOT NULL,
    user_position_id TEXT NOT NULL REFERENCES user_position (id),
    claim_id         TEXT NOT NULL REFERENCES claim (id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX user_position_claim_merge ON user_position_claim (user_position_id, claim_id);
--> statement-breakpoint
CREATE INDEX user_position_claim_claim ON user_position_claim (claim_id);
--> statement-breakpoint
CREATE TRIGGER user_position_claim_append_only BEFORE UPDATE ON user_position_claim
WHEN NEW.id IS NOT OLD.id OR NEW.user_position_id IS NOT OLD.user_position_id
  OR NEW.claim_id IS NOT OLD.claim_id
BEGIN
    SELECT RAISE(ABORT, 'user_position_claim: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER user_position_claim_never_deleted BEFORE DELETE ON user_position_claim
BEGIN
    SELECT RAISE(ABORT, 'user_position_claim: no routine deletion, history is append-only');
END;
