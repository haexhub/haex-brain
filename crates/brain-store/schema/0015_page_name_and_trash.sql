-- 0015_page_name_and_trash: a page can be renamed and moved to a trash (FR-115, FR-116;
-- data-model.md, PageName and PageTrash).
--
-- Rules enforced here
--   * `page.title` never changes: `page_wiki_title_merge` would merge two pages that got the same
--     title on two devices. A new title is a row here instead. Its `id` is the page id that wiki and
--     title derive, so the links already stored for that title lead to it.
--   * Both tables change in place, the last write wins, and nothing is deleted.

CREATE TABLE page_name (
    id       TEXT PRIMARY KEY NOT NULL,
    page_id  TEXT NOT NULL REFERENCES page (id),
    title    TEXT NOT NULL CHECK (length(trim(title)) > 0),
    named_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX page_name_page ON page_name (page_id);
--> statement-breakpoint
CREATE TABLE page_trash (
    id      TEXT PRIMARY KEY NOT NULL REFERENCES page (id),
    trashed INTEGER NOT NULL CHECK (trashed IN (0, 1)),
    at      TEXT NOT NULL
);
