-- 0014_settlement_history: the user can correct a settlement (FR-017; data-model.md,
-- DisagreementSettlement).
--
-- Rules enforced here
--   * A correction is a new row; the earlier ones stay as they are, under the append-only rule of
--     0010. The newest `at`, then the highest `id`, is the one that holds.
--   * So a disagreement can have several rows, and the one-per-disagreement index of 0010 goes. Two
--     devices that settle before they sync both keep their row.

DROP INDEX disagreement_settlement_merge;
--> statement-breakpoint
CREATE INDEX disagreement_settlement_history ON disagreement_settlement (disagreement_id, at);
--> statement-breakpoint
CREATE INDEX disagreement_settlement_decision ON disagreement_settlement (decision_ref);
