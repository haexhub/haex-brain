-- 0005_wiki_merge_indexes: the uniqueness rules of 0000_base and 0001_wiki as merge indexes.
--
-- haex-crdt 0.9 refuses an inline UNIQUE over NOT NULL columns on a synchronised table; the same
-- rule must be a unique index whose name ends in `_merge`. The earlier files are final, so each
-- table is rebuilt here, for fresh and existing databases alike.
--
-- Each table is copied aside, dropped, created again under its own name and filled from the copy.
-- Nothing is renamed: SQLite would check the triggers of other tables that name the missing table.
-- `SELECT *` also carries the metadata columns haex-crdt keeps at the end of each row (clocks and
-- signatures), so a rebuild is no new write and authorship stays. The indexes and triggers of a
-- table go with it and are created again unchanged, after its rows are back.

CREATE TABLE removed_content_blob_rebuild_no_sync AS SELECT * FROM removed_content_blob;
--> statement-breakpoint
DROP TABLE removed_content_blob;
--> statement-breakpoint
CREATE TABLE removed_content_blob (
    id                 TEXT PRIMARY KEY NOT NULL,
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id),
    sha256             TEXT NOT NULL
        CHECK (length(sha256) = 64 AND glob('*[^0-9a-f]*', sha256) = 0)
);
--> statement-breakpoint
INSERT INTO removed_content_blob SELECT * FROM removed_content_blob_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE removed_content_blob_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX removed_content_blob_merge ON removed_content_blob (removed_content_id, sha256);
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
CREATE TABLE wiki_rebuild_no_sync AS SELECT * FROM wiki;
--> statement-breakpoint
DROP TABLE wiki;
--> statement-breakpoint
CREATE TABLE wiki (
    id        TEXT PRIMARY KEY NOT NULL,
    expert_id TEXT NOT NULL REFERENCES expert (id)
);
--> statement-breakpoint
INSERT INTO wiki SELECT * FROM wiki_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE wiki_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX wiki_expert_merge ON wiki (expert_id);
--> statement-breakpoint
CREATE TABLE page_rebuild_no_sync AS SELECT * FROM page;
--> statement-breakpoint
DROP TABLE page;
--> statement-breakpoint
CREATE TABLE page (
    id                  TEXT PRIMARY KEY NOT NULL,
    origin_id           TEXT NOT NULL,
    wiki_id             TEXT NOT NULL REFERENCES wiki (id),
    title               TEXT NOT NULL CHECK (length(trim(title)) > 0),
    kind                TEXT NOT NULL CHECK (kind IN ('concept', 'frame', 'definition', 'overview')),
    current_revision_id TEXT
);
--> statement-breakpoint
INSERT INTO page SELECT * FROM page_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_wiki_title_merge ON page (wiki_id, title);
--> statement-breakpoint
CREATE TABLE page_link_rebuild_no_sync AS SELECT * FROM page_link;
--> statement-breakpoint
DROP TABLE page_link;
--> statement-breakpoint
CREATE TABLE page_link (
    id        TEXT PRIMARY KEY NOT NULL,
    from_page TEXT NOT NULL REFERENCES page (id),
    to_page   TEXT NOT NULL REFERENCES page (id)
);
--> statement-breakpoint
INSERT INTO page_link SELECT * FROM page_link_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_link_rebuild_no_sync;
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
CREATE TABLE structured_value_rebuild_no_sync AS SELECT * FROM structured_value;
--> statement-breakpoint
DROP TABLE structured_value;
--> statement-breakpoint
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
INSERT INTO structured_value SELECT * FROM structured_value_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE structured_value_rebuild_no_sync;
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
CREATE TABLE claim_quote_rebuild_no_sync AS SELECT * FROM claim_quote;
--> statement-breakpoint
DROP TABLE claim_quote;
--> statement-breakpoint
CREATE TABLE claim_quote (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    quote_id TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO claim_quote SELECT * FROM claim_quote_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE claim_quote_rebuild_no_sync;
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
CREATE TABLE claim_frame_rebuild_no_sync AS SELECT * FROM claim_frame;
--> statement-breakpoint
DROP TABLE claim_frame;
--> statement-breakpoint
CREATE TABLE claim_frame (
    id       TEXT PRIMARY KEY NOT NULL,
    claim_id TEXT NOT NULL REFERENCES claim (id),
    frame_id TEXT NOT NULL REFERENCES page (id),
    basis    TEXT NOT NULL CHECK (basis IN ('stated_by_source', 'inferred'))
);
--> statement-breakpoint
INSERT INTO claim_frame SELECT * FROM claim_frame_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE claim_frame_rebuild_no_sync;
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
CREATE TABLE claim_derivation_rebuild_no_sync AS SELECT * FROM claim_derivation;
--> statement-breakpoint
DROP TABLE claim_derivation;
--> statement-breakpoint
CREATE TABLE claim_derivation (
    id            TEXT PRIMARY KEY NOT NULL,
    claim_id      TEXT NOT NULL REFERENCES claim (id),
    from_claim_id TEXT NOT NULL REFERENCES claim (id),
    CHECK (claim_id <> from_claim_id)
);
--> statement-breakpoint
INSERT INTO claim_derivation SELECT * FROM claim_derivation_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE claim_derivation_rebuild_no_sync;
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
CREATE TABLE proposal_payload_removal_rebuild_no_sync AS SELECT * FROM proposal_payload_removal;
--> statement-breakpoint
DROP TABLE proposal_payload_removal;
--> statement-breakpoint
CREATE TABLE proposal_payload_removal (
    id                 TEXT PRIMARY KEY NOT NULL,
    proposal_id        TEXT NOT NULL REFERENCES proposal (id),
    removed_content_id TEXT NOT NULL REFERENCES removed_content (id)
);
--> statement-breakpoint
INSERT INTO proposal_payload_removal SELECT * FROM proposal_payload_removal_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE proposal_payload_removal_rebuild_no_sync;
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
