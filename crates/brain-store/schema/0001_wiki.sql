-- 0001_wiki: experts, wikis, pages, claims with append-only revisions, quotes, intake proposals,
-- and the device-local full-text index (data-model.md, "Wiki structure").
--
-- History rules enforced here
--   * Revisions, structured values, renderings, quotes, quote checks and the link tables are
--     immutable. An UPDATE that changes a column aborts; an UPDATE that writes the same value is a
--     no-op, except that permanent removal scrubs revision content while preserving its ancestry.
--   * No history is deleted routinely. Permanent removal (FR-061) deletes quote, quote-check and
--     source rows after their `removed_content` marker exists; a removed revision remains as a
--     content-free ancestry row.
--   * Only the status columns of a claim (`status`, `evidence_status`, `kind`, `fact_release`,
--     `recheck`) and the stage columns of a proposal change in place.
--   * References to removable history (`quote.source_extraction_id`, `claim_quote.quote_id`,
--     `quote_check.quote_id` and its observed ids, `claim_revision.parent_revision_id`) are
--     deliberately not foreign keys: after a removal they resolve through `removed_content` and
--     read as "removed" instead of dangling.
--   * Multi-column rules on mutable columns (the fact rule of FR-058, evidence status for facts
--     only) are not CHECK constraints, because a column-wise merge could pass through a state that
--     breaks them. `brain-core` decides them and `brain-store` re-checks them on every write.

CREATE TABLE expert (
    id                 TEXT PRIMARY KEY NOT NULL,
    name               TEXT NOT NULL CHECK (length(trim(name)) > 0),
    domain_description TEXT NOT NULL
);
--> statement-breakpoint
-- Exactly one wiki per expert (FR-001): `expert_id` is unique, and the repository creates an
-- expert and its wiki in one transaction.
CREATE TABLE wiki (
    id        TEXT PRIMARY KEY NOT NULL,
    expert_id TEXT NOT NULL REFERENCES expert (id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX wiki_expert_merge ON wiki (expert_id);
--> statement-breakpoint
-- A frame is a page of kind `frame`. `current_revision_id` is the pointer data-model.md names;
-- no page-revision table is specified yet, so it carries no foreign key.
CREATE TABLE page (
    id                  TEXT PRIMARY KEY NOT NULL,
    origin_id           TEXT NOT NULL,
    wiki_id             TEXT NOT NULL REFERENCES wiki (id),
    title               TEXT NOT NULL CHECK (length(trim(title)) > 0),
    kind                TEXT NOT NULL CHECK (kind IN ('concept', 'frame', 'definition', 'overview')),
    current_revision_id TEXT
);
--> statement-breakpoint
CREATE UNIQUE INDEX page_wiki_title_merge ON page (wiki_id, title);
--> statement-breakpoint
CREATE TABLE page_link (
    id        TEXT PRIMARY KEY NOT NULL,
    from_page TEXT NOT NULL REFERENCES page (id),
    to_page   TEXT NOT NULL REFERENCES page (id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX page_link_from_to_merge ON page_link (from_page, to_page);
--> statement-breakpoint
CREATE TRIGGER page_link_append_only BEFORE UPDATE ON page_link
WHEN NEW.id IS NOT OLD.id OR NEW.from_page IS NOT OLD.from_page
  OR NEW.to_page IS NOT OLD.to_page
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER page_link_never_deleted BEFORE DELETE ON page_link
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
--> statement-breakpoint
CREATE TABLE claim (
    id                TEXT PRIMARY KEY NOT NULL,
    origin_id         TEXT NOT NULL,
    page_id           TEXT NOT NULL REFERENCES page (id),
    class             TEXT NOT NULL CHECK (class IN ('structured', 'free_text')),
    type              TEXT NOT NULL CHECK (type IN (
        'definition', 'formula', 'measured_value', 'event', 'software_behaviour', 'procedure',
        'assessment', 'opinion')),
    kind              TEXT NOT NULL CHECK (kind IN ('fact', 'position')),
    status            TEXT NOT NULL CHECK (status IN ('proposed', 'integrated', 'disagreeing', 'retired')),
    evidence_status   TEXT CHECK (evidence_status IN (
        'single_source', 'corroborated', 'contested', 'superseded')),
    fact_release      TEXT NOT NULL CHECK (fact_release IN ('none', 'user_released')),
    frame_independent INTEGER NOT NULL CHECK (frame_independent IN (0, 1)),
    recheck           INTEGER NOT NULL CHECK (recheck IN (0, 1)),
    valid_from        TEXT,
    valid_to          TEXT,
    published_at      TEXT,
    recorded_at       TEXT,
    derived           INTEGER NOT NULL CHECK (derived IN (0, 1))
);
--> statement-breakpoint
CREATE INDEX claim_page ON claim (page_id);
--> statement-breakpoint
CREATE TRIGGER claim_status_columns_only BEFORE UPDATE ON claim
WHEN NEW.id IS NOT OLD.id OR NEW.origin_id IS NOT OLD.origin_id OR NEW.page_id IS NOT OLD.page_id
  OR NEW.class IS NOT OLD.class OR NEW.type IS NOT OLD.type
  OR NEW.frame_independent IS NOT OLD.frame_independent OR NEW.valid_from IS NOT OLD.valid_from
  OR NEW.valid_to IS NOT OLD.valid_to OR NEW.published_at IS NOT OLD.published_at
  OR NEW.recorded_at IS NOT OLD.recorded_at OR NEW.derived IS NOT OLD.derived
BEGIN
    SELECT RAISE(ABORT, 'claim: only status columns change in place');
END;
--> statement-breakpoint
CREATE TRIGGER claim_never_deleted BEFORE DELETE ON claim
BEGIN
    SELECT RAISE(ABORT, 'claim: no routine deletion, history is append-only');
END;
--> statement-breakpoint
-- A revision never changes. `parent_revision_id` is NULL for the first revision of a claim; the
-- current revision is the one no other revision names as its parent.
CREATE TABLE claim_revision (
    id                 TEXT PRIMARY KEY NOT NULL,
    claim_id           TEXT NOT NULL REFERENCES claim (id),
    parent_revision_id TEXT,
    text               TEXT,
    duplicate_key      TEXT NOT NULL,
    author_kind        TEXT NOT NULL CHECK (author_kind IN ('user', 'code', 'model')),
    author_ref         TEXT NOT NULL CHECK (length(trim(author_ref)) > 0),
    reason             TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    at                 TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX claim_revision_claim ON claim_revision (claim_id);
--> statement-breakpoint
CREATE INDEX claim_revision_parent ON claim_revision (parent_revision_id);
--> statement-breakpoint
CREATE TRIGGER claim_revision_append_only BEFORE UPDATE ON claim_revision
WHEN NOT (
    EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'claim_revision')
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
CREATE TRIGGER claim_revision_removal_only BEFORE DELETE ON claim_revision
BEGIN
    SELECT RAISE(ABORT, 'claim_revision: append-only, preserve ancestry during permanent removal');
END;
--> statement-breakpoint
-- Language-neutral content of a structured claim. The JSON columns hold the serialized
-- `brain-core` types; `subject_key` and `property_key` are the comparable forms for the
-- structured lookup of research R10.
CREATE TABLE structured_value (
    id                TEXT PRIMARY KEY NOT NULL,
    claim_revision_id TEXT NOT NULL REFERENCES claim_revision (id),
    subject           TEXT NOT NULL,
    property          TEXT,
    value             TEXT NOT NULL,
    scope             TEXT NOT NULL,
    qualifiers        TEXT NOT NULL,
    polarity          TEXT NOT NULL CHECK (polarity IN ('affirmed', 'negated')),
    qualification     TEXT NOT NULL,
    bound_qualifiers  TEXT NOT NULL,
    position          TEXT,
    subject_key       TEXT NOT NULL,
    property_key      TEXT
);
--> statement-breakpoint
CREATE UNIQUE INDEX structured_value_revision_merge ON structured_value (claim_revision_id);
--> statement-breakpoint
CREATE INDEX structured_value_lookup ON structured_value (subject_key, property_key);
--> statement-breakpoint
CREATE TRIGGER structured_value_append_only BEFORE UPDATE ON structured_value
WHEN NEW.id IS NOT OLD.id OR NEW.claim_revision_id IS NOT OLD.claim_revision_id
  OR NEW.subject IS NOT OLD.subject OR NEW.property IS NOT OLD.property
  OR NEW.value IS NOT OLD.value OR NEW.scope IS NOT OLD.scope
  OR NEW.qualifiers IS NOT OLD.qualifiers OR NEW.polarity IS NOT OLD.polarity
  OR NEW.qualification IS NOT OLD.qualification
  OR NEW.bound_qualifiers IS NOT OLD.bound_qualifiers OR NEW.position IS NOT OLD.position
  OR NEW.subject_key IS NOT OLD.subject_key OR NEW.property_key IS NOT OLD.property_key
BEGIN
    SELECT RAISE(ABORT, 'structured_value: append-only, belongs to an immutable revision');
END;
--> statement-breakpoint
CREATE TRIGGER structured_value_removal_only BEFORE DELETE ON structured_value
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.claim_revision_id AND kind = 'claim_revision')
BEGIN
    SELECT RAISE(ABORT, 'structured_value: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- A machine-made wording of a revision. Never evidence (FR-038). `model_record_id` names a model
-- record of a later migration, so it carries no foreign key here.
CREATE TABLE rendering (
    id                TEXT PRIMARY KEY NOT NULL,
    claim_revision_id TEXT NOT NULL REFERENCES claim_revision (id),
    text              TEXT NOT NULL,
    language          TEXT NOT NULL CHECK (length(trim(language)) > 0),
    machine_made      INTEGER NOT NULL CHECK (machine_made = 1),
    model_record_id   TEXT
);
--> statement-breakpoint
CREATE INDEX rendering_revision ON rendering (claim_revision_id);
--> statement-breakpoint
CREATE TRIGGER rendering_append_only BEFORE UPDATE ON rendering
WHEN NEW.id IS NOT OLD.id OR NEW.claim_revision_id IS NOT OLD.claim_revision_id
  OR NEW.text IS NOT OLD.text OR NEW.language IS NOT OLD.language
  OR NEW.machine_made IS NOT OLD.machine_made OR NEW.model_record_id IS NOT OLD.model_record_id
BEGIN
    SELECT RAISE(ABORT, 'rendering: append-only, belongs to an immutable revision');
END;
--> statement-breakpoint
CREATE TRIGGER rendering_removal_only BEFORE DELETE ON rendering
WHEN NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.claim_revision_id AND kind = 'claim_revision')
BEGIN
    SELECT RAISE(ABORT, 'rendering: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- Text exactly as in the extracted text of one source extraction. `span_*` are byte offsets in
-- that extracted text; `normalized_*` is the span in its normalised text, from which the quote
-- id is derived and which cross-wiki matching uses (FR-082). The evidence excerpt (FR-094):
-- `excerpt_text` is the original extracted text of the excerpt, while `excerpt_start` and
-- `excerpt_end` are offsets in the normalised text and hold the quote's normalised span.
-- `page` is known for some PDFs; `path` and the cited lines belong to a repository quote and
-- only to one (0002_sources checks the path against the extraction). Verification at intake is
-- set by code only (FR-037); later verifications are quote checks. `verified_on_device` is a
-- label, not a reference to `known_devices`.
CREATE TABLE quote (
    id                   TEXT PRIMARY KEY NOT NULL,
    source_extraction_id TEXT NOT NULL,
    text                 TEXT NOT NULL CHECK (length(text) > 0),
    language             TEXT NOT NULL CHECK (length(trim(language)) > 0),
    span_start           INTEGER NOT NULL CHECK (span_start >= 0),
    span_end             INTEGER NOT NULL,
    normalized_start     INTEGER NOT NULL CHECK (normalized_start >= 0),
    normalized_end       INTEGER NOT NULL,
    excerpt_text         TEXT NOT NULL CHECK (length(excerpt_text) > 0),
    excerpt_start        INTEGER NOT NULL CHECK (excerpt_start >= 0),
    excerpt_end          INTEGER NOT NULL,
    excerpt_cut          TEXT NOT NULL CHECK (excerpt_cut IN (
        'paragraph', 'paragraphs', 'sentences', 'words', 'quote_only', 'lines')),
    page                 INTEGER CHECK (page >= 1),
    path                 TEXT CHECK (length(path) > 0),
    line_start           INTEGER CHECK (line_start >= 1),
    line_end             INTEGER,
    verified_at          TEXT NOT NULL,
    verified_on_device   TEXT NOT NULL CHECK (length(trim(verified_on_device)) > 0),
    verifier_version     TEXT NOT NULL CHECK (length(trim(verifier_version)) > 0),
    CHECK (span_end > span_start),
    CHECK (normalized_end > normalized_start),
    CHECK (excerpt_start <= normalized_start AND normalized_end <= excerpt_end),
    CHECK (
        (path IS NULL AND line_start IS NULL AND line_end IS NULL)
        OR (path IS NOT NULL AND line_start IS NOT NULL AND line_end IS NOT NULL
            AND line_end >= line_start)
    ),
    CHECK (excerpt_cut <> 'lines' OR path IS NOT NULL)
);
--> statement-breakpoint
CREATE INDEX quote_source_extraction ON quote (source_extraction_id);
--> statement-breakpoint
CREATE TRIGGER quote_append_only BEFORE UPDATE ON quote
WHEN NEW.id IS NOT OLD.id OR NEW.source_extraction_id IS NOT OLD.source_extraction_id
  OR NEW.text IS NOT OLD.text OR NEW.language IS NOT OLD.language
  OR NEW.span_start IS NOT OLD.span_start OR NEW.span_end IS NOT OLD.span_end
  OR NEW.normalized_start IS NOT OLD.normalized_start
  OR NEW.normalized_end IS NOT OLD.normalized_end
  OR NEW.excerpt_text IS NOT OLD.excerpt_text OR NEW.excerpt_start IS NOT OLD.excerpt_start
  OR NEW.excerpt_end IS NOT OLD.excerpt_end OR NEW.excerpt_cut IS NOT OLD.excerpt_cut
  OR NEW.page IS NOT OLD.page OR NEW.path IS NOT OLD.path
  OR NEW.line_start IS NOT OLD.line_start OR NEW.line_end IS NOT OLD.line_end
  OR NEW.verified_at IS NOT OLD.verified_at
  OR NEW.verified_on_device IS NOT OLD.verified_on_device
  OR NEW.verifier_version IS NOT OLD.verifier_version
BEGIN
    SELECT RAISE(ABORT, 'quote: append-only, evidence never changes');
END;
--> statement-breakpoint
CREATE TRIGGER quote_removal_only BEFORE DELETE ON quote
WHEN NOT EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'quote')
BEGIN
    SELECT RAISE(ABORT, 'quote: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
-- Every later verification of a quote by re-fetch or against a matching local full copy
-- (FR-097, FR-098). An unreachable source observed nothing; a changed source names its new
-- version and, where its text was read, the extraction; every other outcome names the version
-- and the extraction it read. `quote_id` and the observed ids are logical references (see the
-- header).
CREATE TABLE quote_check (
    id                            TEXT PRIMARY KEY NOT NULL,
    quote_id                      TEXT NOT NULL,
    checked_at                    TEXT NOT NULL,
    checked_on_device             TEXT NOT NULL CHECK (length(trim(checked_on_device)) > 0),
    outcome                       TEXT NOT NULL CHECK (outcome IN (
        'verified', 'verified_against_full_copy', 'quote_missing', 'source_changed',
        'unreachable')),
    observed_source_version_id    TEXT,
    observed_source_extraction_id TEXT,
    verifier_version              TEXT NOT NULL CHECK (length(trim(verifier_version)) > 0),
    CHECK (
        (outcome = 'unreachable'
            AND observed_source_version_id IS NULL AND observed_source_extraction_id IS NULL)
        OR (outcome = 'source_changed' AND observed_source_version_id IS NOT NULL)
        OR (outcome IN ('verified', 'verified_against_full_copy', 'quote_missing')
            AND observed_source_version_id IS NOT NULL
            AND observed_source_extraction_id IS NOT NULL)
    )
);
--> statement-breakpoint
CREATE INDEX quote_check_quote ON quote_check (quote_id);
--> statement-breakpoint
CREATE TRIGGER quote_check_append_only BEFORE UPDATE ON quote_check
WHEN NEW.id IS NOT OLD.id OR NEW.quote_id IS NOT OLD.quote_id
  OR NEW.checked_at IS NOT OLD.checked_at OR NEW.checked_on_device IS NOT OLD.checked_on_device
  OR NEW.outcome IS NOT OLD.outcome
  OR NEW.observed_source_version_id IS NOT OLD.observed_source_version_id
  OR NEW.observed_source_extraction_id IS NOT OLD.observed_source_extraction_id
  OR NEW.verifier_version IS NOT OLD.verifier_version
BEGIN
    SELECT RAISE(ABORT, 'quote_check: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER quote_check_removal_only BEFORE DELETE ON quote_check
WHEN NOT EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.quote_id AND kind = 'quote')
BEGIN
    SELECT RAISE(ABORT, 'quote_check: append-only, only permanent removal of its quote deletes');
END;
--> statement-breakpoint
-- Many-to-many: a claim cites several quotes, a quote supports several claims. `quote_id` is a
-- logical reference (see the header).
CREATE TABLE claim_quote (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    quote_id TEXT NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX claim_quote_merge ON claim_quote (claim_id, quote_id);
--> statement-breakpoint
CREATE INDEX claim_quote_quote ON claim_quote (quote_id);
--> statement-breakpoint
CREATE TRIGGER claim_quote_append_only BEFORE UPDATE ON claim_quote
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id OR NEW.quote_id IS NOT OLD.quote_id
BEGIN
    SELECT RAISE(ABORT, 'claim_quote: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_quote_never_deleted BEFORE DELETE ON claim_quote
BEGIN
    SELECT RAISE(ABORT, 'claim_quote: append-only, support is never withdrawn');
END;
--> statement-breakpoint
CREATE TABLE claim_frame (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    frame_id TEXT NOT NULL REFERENCES page (id),
    basis    TEXT NOT NULL CHECK (basis IN ('stated_by_source', 'inferred'))
);
--> statement-breakpoint
CREATE UNIQUE INDEX claim_frame_merge ON claim_frame (claim_id, frame_id);
--> statement-breakpoint
CREATE TRIGGER claim_frame_targets_frame BEFORE INSERT ON claim_frame
WHEN NOT EXISTS (SELECT 1 FROM page WHERE id = NEW.frame_id AND kind = 'frame')
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: target page is not a frame');
END;
--> statement-breakpoint
CREATE TRIGGER claim_frame_append_only BEFORE UPDATE ON claim_frame
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id OR NEW.frame_id IS NOT OLD.frame_id
  OR NEW.basis IS NOT OLD.basis
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_frame_never_deleted BEFORE DELETE ON claim_frame
BEGIN
    SELECT RAISE(ABORT, 'claim_frame: append-only');
END;
--> statement-breakpoint
CREATE TABLE claim_derivation (
    id            TEXT PRIMARY KEY NOT NULL,
    claim_id      TEXT NOT NULL REFERENCES claim (id),
    from_claim_id TEXT NOT NULL REFERENCES claim (id),
    CHECK (claim_id <> from_claim_id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX claim_derivation_merge ON claim_derivation (claim_id, from_claim_id);
--> statement-breakpoint
CREATE TRIGGER claim_derivation_append_only BEFORE UPDATE ON claim_derivation
WHEN NEW.id IS NOT OLD.id OR NEW.claim_id IS NOT OLD.claim_id
  OR NEW.from_claim_id IS NOT OLD.from_claim_id
BEGIN
    SELECT RAISE(ABORT, 'claim_derivation: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER claim_derivation_never_deleted BEFORE DELETE ON claim_derivation
BEGIN
    SELECT RAISE(ABORT, 'claim_derivation: append-only');
END;
--> statement-breakpoint
-- One row per intake proposal and actor (FR-091). `claim_draft`, `source_ref` (a JSON array of
-- source-version ids) and `check_results` are JSON. Only the stage columns change, and only
-- forward; a rejection always carries a reason (FR-005).
CREATE TABLE proposal (
    id               TEXT PRIMARY KEY NOT NULL,
    actor_kind       TEXT NOT NULL CHECK (actor_kind IN ('user', 'assistant', 'agent')),
    actor_ref        TEXT,
    actor_level      TEXT CHECK (actor_level IN ('off', 'read', 'read_propose')),
    claim_draft      TEXT NOT NULL,
    source_ref       TEXT NOT NULL,
    stage            TEXT NOT NULL CHECK (stage IN ('proposed', 'checked', 'integrated', 'rejected')),
    check_results    TEXT NOT NULL,
    rejection_reason TEXT,
    claim_id         TEXT REFERENCES claim (id),
    proposed_at      TEXT NOT NULL,
    CHECK (stage <> 'rejected' OR length(trim(coalesce(rejection_reason, ''))) > 0),
    CHECK (
        (actor_kind = 'user' AND actor_ref IS NULL AND actor_level IS NULL)
        OR (actor_kind = 'assistant' AND actor_ref IS NOT NULL AND actor_level IS NULL)
        OR (actor_kind = 'agent' AND actor_ref IS NOT NULL AND actor_level IS NOT NULL)
    )
);
--> statement-breakpoint
CREATE TABLE proposal_payload_removal (
    id                 TEXT PRIMARY KEY NOT NULL,
    proposal_id        TEXT NOT NULL REFERENCES proposal (id),
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id)
);
--> statement-breakpoint
CREATE UNIQUE INDEX proposal_payload_removal_merge ON proposal_payload_removal (proposal_id, removed_content_id);
--> statement-breakpoint
CREATE TRIGGER proposal_payload_removal_append_only BEFORE UPDATE ON proposal_payload_removal
WHEN NEW.id IS NOT OLD.id OR NEW.proposal_id IS NOT OLD.proposal_id
  OR NEW.removed_content_id IS NOT OLD.removed_content_id
BEGIN
    SELECT RAISE(ABORT, 'proposal_payload_removal: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_payload_removal_never_deleted BEFORE DELETE ON proposal_payload_removal
BEGIN
    SELECT RAISE(ABORT, 'proposal_payload_removal: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_immutable_columns BEFORE UPDATE ON proposal
WHEN NEW.id IS NOT OLD.id OR NEW.actor_kind IS NOT OLD.actor_kind
  OR NEW.actor_ref IS NOT OLD.actor_ref OR NEW.actor_level IS NOT OLD.actor_level
  OR (NEW.claim_draft IS NOT OLD.claim_draft AND NOT (
      NEW.claim_draft = '{}' AND EXISTS (
          SELECT 1 FROM proposal_payload_removal r WHERE r.proposal_id = OLD.id)))
  OR NEW.source_ref IS NOT OLD.source_ref
  OR NEW.proposed_at IS NOT OLD.proposed_at
BEGIN
    SELECT RAISE(ABORT, 'proposal: only the stage columns change in place');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_stage_moves_forward BEFORE UPDATE ON proposal
WHEN NEW.stage IS NOT OLD.stage AND NOT (
    (OLD.stage = 'proposed' AND NEW.stage IN ('checked', 'rejected', 'integrated'))
    OR (OLD.stage = 'checked' AND NEW.stage IN ('rejected', 'integrated'))
)
BEGIN
    SELECT RAISE(ABORT, 'proposal: a stage only moves forward');
END;
--> statement-breakpoint
CREATE TRIGGER proposal_never_deleted BEFORE DELETE ON proposal
BEGIN
    SELECT RAISE(ABORT, 'proposal: no routine deletion');
END;
--> statement-breakpoint
-- Removal records of 0000_base never change and are never deleted (FR-061).
CREATE TRIGGER removed_content_append_only BEFORE UPDATE ON removed_content
WHEN NEW.id IS NOT OLD.id OR NEW.kind IS NOT OLD.kind OR NEW.removed_at IS NOT OLD.removed_at
  OR NEW.reason IS NOT OLD.reason
BEGIN
    SELECT RAISE(ABORT, 'removed_content: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER removed_content_never_deleted BEFORE DELETE ON removed_content
BEGIN
    SELECT RAISE(ABORT, 'removed_content: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER removed_content_blob_append_only BEFORE UPDATE ON removed_content_blob
WHEN NEW.id IS NOT OLD.id OR NEW.removed_content_id IS NOT OLD.removed_content_id
  OR NEW.sha256 IS NOT OLD.sha256
BEGIN
    SELECT RAISE(ABORT, 'removed_content_blob: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER removed_content_blob_never_deleted BEFORE DELETE ON removed_content_blob
BEGIN
    SELECT RAISE(ABORT, 'removed_content_blob: append-only');
END;
--> statement-breakpoint
-- Device-local full-text index of the claims on this device, rebuilt from the synchronised
-- claims (research R10). A virtual table cannot carry a foreign key or a trigger, so
-- `brain-store` checks `vault_device_uuid` against `known_devices` before every write.
CREATE VIRTUAL TABLE claim_fts_no_sync USING fts5(
    claim_id UNINDEXED,
    vault_device_uuid UNINDEXED,
    text,
    tokenize = 'unicode61 remove_diacritics 2'
);
