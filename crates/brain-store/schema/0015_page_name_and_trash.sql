-- 0015_page_name_and_trash: a page can be renamed and moved to a trash (FR-115, FR-116;
-- data-model.md, PageName and PageTrash).
--
-- Rules enforced here
--   * `page.title` never changes: `page_wiki_title_merge` would merge two pages that got the same
--     title on two devices. Every rename is a new row here instead, which never changes, so that no
--     row mixes what two devices wrote. `title_id` is the page id that wiki and title derive, so
--     the links already stored for that title lead to the page.
--   * The trash state changes in place, the last write wins, and nothing is deleted.

CREATE TABLE page_name (
    id       TEXT PRIMARY KEY NOT NULL,
    title_id TEXT NOT NULL,
    page_id  TEXT NOT NULL REFERENCES page (id),
    title    TEXT NOT NULL CHECK (length(trim(title)) > 0),
    named_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX page_name_page ON page_name (page_id);
--> statement-breakpoint
CREATE INDEX page_name_title ON page_name (title_id);
--> statement-breakpoint
CREATE TRIGGER page_name_append_only BEFORE UPDATE ON page_name
WHEN NEW.id IS NOT OLD.id OR NEW.title_id IS NOT OLD.title_id OR NEW.page_id IS NOT OLD.page_id
  OR NEW.title IS NOT OLD.title OR NEW.named_at IS NOT OLD.named_at
BEGIN
    SELECT RAISE(ABORT, 'page_name: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER page_name_never_deleted BEFORE DELETE ON page_name
BEGIN
    SELECT RAISE(ABORT, 'page_name: append-only');
END;
--> statement-breakpoint
CREATE TABLE page_trash (
    id      TEXT PRIMARY KEY NOT NULL REFERENCES page (id),
    trashed INTEGER NOT NULL CHECK (trashed IN (0, 1)),
    at      TEXT NOT NULL
);
