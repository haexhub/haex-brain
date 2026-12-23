-- 0004_page_text: the versioned prose of a wiki page, the rows derived from it, and the
-- device-local full-text index of the current texts (data-model.md, "Page text"; research R18).
--
-- Rules enforced here, as in 0001_wiki
--   * A page version never changes. Its parents and the rows derived from its text (links, claim
--     references, tags, properties) never change either. Permanent removal (FR-061) scrubs the
--     text of a version and deletes its derived rows after its `removed_content` marker (kind
--     `page_version`) exists; the version and its parent rows stay as content-free ancestry, so a
--     fork and its merge remain readable.
--   * `page_version_parent.parent_version_id`, `page_version_link.to_page_id` and
--     `page_version_claim_ref.claim_id` are deliberately not foreign keys. A parent may be a
--     removed version, a link may name a page that does not exist yet and starts to resolve when
--     it is added, and a claim reference resolves to "missing" or "removed" when read.
--   * A text is at most 256 KiB (FR-108). The check is on bytes; `brain-core` refuses a longer text
--     with the reason before anything is written.
--   * Heads and conflicts are computed: a head is a version no other version names as a parent.
--   * Every synchronised table has one `id`; the derived tables get theirs from the columns that
--     identify the row (`brain_core::ids`), so two devices derive the same id for the same row.

CREATE TABLE page_version (
    id          TEXT PRIMARY KEY NOT NULL,
    page_id     TEXT NOT NULL REFERENCES page (id),
    text        TEXT CHECK (text IS NULL OR length(CAST(text AS BLOB)) <= 262144),
    size        INTEGER NOT NULL CHECK (size >= 0 AND size <= 262144),
    author_kind TEXT NOT NULL CHECK (author_kind IN ('user', 'code', 'model')),
    author_ref  TEXT NOT NULL CHECK (length(trim(author_ref)) > 0),
    reason      TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    at          TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX page_version_page ON page_version (page_id);
--> statement-breakpoint
CREATE TRIGGER page_version_append_only BEFORE UPDATE ON page_version
WHEN NOT (
    EXISTS (SELECT 1 FROM removed_content WHERE id = OLD.id AND kind = 'page_version')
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
CREATE TRIGGER page_version_removal_only BEFORE DELETE ON page_version
BEGIN
    SELECT RAISE(ABORT, 'page_version: append-only, preserve ancestry during permanent removal');
END;
--> statement-breakpoint
-- None for the first version of a page, one for an edit, several for a merge.
CREATE TABLE page_version_parent (
    id                TEXT PRIMARY KEY NOT NULL,
    version_id        TEXT NOT NULL REFERENCES page_version (id),
    parent_version_id TEXT NOT NULL
);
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
-- A `[[Page]]`, `[[Page#Section|Alias]]` or `![[Page]]`. `heading` and `alias` are '' when the
-- text has none, so that the columns that identify the row are never NULL.
CREATE TABLE page_version_link (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    to_page_id TEXT NOT NULL,
    heading    TEXT NOT NULL,
    alias      TEXT NOT NULL,
    embed      INTEGER NOT NULL CHECK (embed IN (0, 1))
);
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
-- A `{{claim:<id>}}` or `![[claim:<id>]]`.
CREATE TABLE page_version_claim_ref (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    claim_id   TEXT NOT NULL,
    embed      INTEGER NOT NULL CHECK (embed IN (0, 1))
);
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
-- A `#tag` outside code, lowercased.
CREATE TABLE page_version_tag (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    tag        TEXT NOT NULL CHECK (length(tag) > 0)
);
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
-- One row per value of a flat key of the metadata block; `position` is the place of the value in
-- its list, 0 for a scalar.
CREATE TABLE page_version_property (
    id         TEXT PRIMARY KEY NOT NULL,
    version_id TEXT NOT NULL REFERENCES page_version (id),
    key        TEXT NOT NULL CHECK (length(key) > 0),
    value      TEXT NOT NULL,
    position   INTEGER NOT NULL CHECK (position >= 0)
);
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
--> statement-breakpoint
-- Device-local full-text index of the head texts of the pages on this device, rebuilt from the
-- synchronised versions. A virtual table cannot carry a foreign key or a trigger, so
-- `brain-store` checks `vault_device_uuid` against `known_devices` before every write.
CREATE VIRTUAL TABLE page_fts_no_sync USING fts5(
    page_id UNINDEXED,
    vault_device_uuid UNINDEXED,
    text,
    tokenize = 'unicode61 remove_diacritics 2'
);
