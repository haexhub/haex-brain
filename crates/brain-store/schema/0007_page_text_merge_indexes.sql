-- 0007_page_text_merge_indexes: the uniqueness rules of 0004_page_text as merge indexes. The header
-- of 0005_wiki_merge_indexes explains the rebuild.

CREATE TABLE page_version_parent_rebuild_no_sync AS SELECT * FROM page_version_parent;
--> statement-breakpoint
DROP TABLE page_version_parent;
--> statement-breakpoint
CREATE TABLE page_version_parent (
    id                TEXT PRIMARY KEY NOT NULL,
    version_id        TEXT NOT NULL REFERENCES page_version (id),
    parent_version_id TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO page_version_parent SELECT * FROM page_version_parent_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_version_parent_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_version_parent_merge ON page_version_parent (version_id, parent_version_id);
--> statement-breakpoint
CREATE INDEX page_version_parent_parent ON page_version_parent (parent_version_id);
--> statement-breakpoint
CREATE TRIGGER page_version_parent_append_only BEFORE UPDATE ON page_version_parent
WHEN NEW.id IS NOT OLD.id OR NEW.version_id IS NOT OLD.version_id
  OR NEW.parent_version_id IS NOT OLD.parent_version_id
BEGIN
    SELECT RAISE(ABORT, 'page_version_parent: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER page_version_parent_never_deleted BEFORE DELETE ON page_version_parent
BEGIN
    SELECT RAISE(ABORT, 'page_version_parent: append-only, preserve ancestry');
END;
--> statement-breakpoint
CREATE TABLE page_version_link_rebuild_no_sync AS SELECT * FROM page_version_link;
--> statement-breakpoint
DROP TABLE page_version_link;
--> statement-breakpoint
CREATE TABLE page_version_link (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    to_page_id TEXT NOT NULL,
    heading    TEXT NOT NULL,
    alias      TEXT NOT NULL,
    embed      INTEGER NOT NULL CHECK (embed IN (0, 1))
);
--> statement-breakpoint
INSERT INTO page_version_link SELECT * FROM page_version_link_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_version_link_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_version_link_merge ON page_version_link (version_id, to_page_id, heading, alias, embed);
--> statement-breakpoint
CREATE INDEX page_version_link_target ON page_version_link (to_page_id);
--> statement-breakpoint
CREATE TRIGGER page_version_link_append_only BEFORE UPDATE ON page_version_link
WHEN NEW.id IS NOT OLD.id OR NEW.version_id IS NOT OLD.version_id
  OR NEW.to_page_id IS NOT OLD.to_page_id OR NEW.heading IS NOT OLD.heading
  OR NEW.alias IS NOT OLD.alias OR NEW.embed IS NOT OLD.embed
BEGIN
    SELECT RAISE(ABORT, 'page_version_link: append-only, belongs to an immutable version');
END;
--> statement-breakpoint
CREATE TRIGGER page_version_link_removal_only BEFORE DELETE ON page_version_link
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.version_id AND kind = 'page_version')
BEGIN
    SELECT RAISE(ABORT, 'page_version_link: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE page_version_claim_ref_rebuild_no_sync AS SELECT * FROM page_version_claim_ref;
--> statement-breakpoint
DROP TABLE page_version_claim_ref;
--> statement-breakpoint
CREATE TABLE page_version_claim_ref (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    claim_id   TEXT NOT NULL,
    embed      INTEGER NOT NULL CHECK (embed IN (0, 1))
);
--> statement-breakpoint
INSERT INTO page_version_claim_ref SELECT * FROM page_version_claim_ref_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_version_claim_ref_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_version_claim_ref_merge ON page_version_claim_ref (version_id, claim_id, embed);
--> statement-breakpoint
CREATE INDEX page_version_claim_ref_claim ON page_version_claim_ref (claim_id);
--> statement-breakpoint
CREATE TRIGGER page_version_claim_ref_append_only BEFORE UPDATE ON page_version_claim_ref
WHEN NEW.id IS NOT OLD.id OR NEW.version_id IS NOT OLD.version_id
  OR NEW.claim_id IS NOT OLD.claim_id OR NEW.embed IS NOT OLD.embed
BEGIN
    SELECT RAISE(ABORT, 'page_version_claim_ref: append-only, belongs to an immutable version');
END;
--> statement-breakpoint
CREATE TRIGGER page_version_claim_ref_removal_only BEFORE DELETE ON page_version_claim_ref
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.version_id AND kind = 'page_version')
BEGIN
    SELECT RAISE(ABORT, 'page_version_claim_ref: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE page_version_tag_rebuild_no_sync AS SELECT * FROM page_version_tag;
--> statement-breakpoint
DROP TABLE page_version_tag;
--> statement-breakpoint
CREATE TABLE page_version_tag (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    tag        TEXT NOT NULL CHECK (length(tag) > 0)
);
--> statement-breakpoint
INSERT INTO page_version_tag SELECT * FROM page_version_tag_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_version_tag_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_version_tag_merge ON page_version_tag (version_id, tag);
--> statement-breakpoint
CREATE INDEX page_version_tag_tag ON page_version_tag (tag);
--> statement-breakpoint
CREATE TRIGGER page_version_tag_append_only BEFORE UPDATE ON page_version_tag
WHEN NEW.id IS NOT OLD.id OR NEW.version_id IS NOT OLD.version_id OR NEW.tag IS NOT OLD.tag
BEGIN
    SELECT RAISE(ABORT, 'page_version_tag: append-only, belongs to an immutable version');
END;
--> statement-breakpoint
CREATE TRIGGER page_version_tag_removal_only BEFORE DELETE ON page_version_tag
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.version_id AND kind = 'page_version')
BEGIN
    SELECT RAISE(ABORT, 'page_version_tag: append-only, only permanent removal deletes');
END;
--> statement-breakpoint
CREATE TABLE page_version_property_rebuild_no_sync AS SELECT * FROM page_version_property;
--> statement-breakpoint
DROP TABLE page_version_property;
--> statement-breakpoint
CREATE TABLE page_version_property (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    key        TEXT NOT NULL CHECK (length(key) > 0),
    value      TEXT NOT NULL,
    position   INTEGER NOT NULL CHECK (position >= 0)
);
--> statement-breakpoint
INSERT INTO page_version_property SELECT * FROM page_version_property_rebuild_no_sync;
--> statement-breakpoint
DROP TABLE page_version_property_rebuild_no_sync;
--> statement-breakpoint
CREATE UNIQUE INDEX page_version_property_merge ON page_version_property (version_id, key, position);
--> statement-breakpoint
CREATE INDEX page_version_property_key ON page_version_property (key, value);
--> statement-breakpoint
CREATE TRIGGER page_version_property_append_only BEFORE UPDATE ON page_version_property
WHEN NEW.id IS NOT OLD.id OR NEW.version_id IS NOT OLD.version_id OR NEW.key IS NOT OLD.key
  OR NEW.value IS NOT OLD.value OR NEW.position IS NOT OLD.position
BEGIN
    SELECT RAISE(ABORT, 'page_version_property: append-only, belongs to an immutable version');
END;
--> statement-breakpoint
CREATE TRIGGER page_version_property_removal_only BEFORE DELETE ON page_version_property
WHEN COALESCE((SELECT value FROM haex_crdt_configs_no_sync WHERE key = 'triggers_enabled'), '1') = '1'
AND NOT EXISTS (
    SELECT 1 FROM removed_content WHERE id = OLD.version_id AND kind = 'page_version')
BEGIN
    SELECT RAISE(ABORT, 'page_version_property: append-only, only permanent removal deletes');
END;
