-- Existing CLI and vault databases already recorded 0001_wiki before page_link became
-- append-only. Install the same boundary triggers for those databases as well as fresh ones.
CREATE TRIGGER IF NOT EXISTS page_link_append_only BEFORE UPDATE ON page_link
WHEN NEW.from_page IS NOT OLD.from_page OR NEW.to_page IS NOT OLD.to_page
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
--> statement-breakpoint
CREATE TRIGGER IF NOT EXISTS page_link_never_deleted BEFORE DELETE ON page_link
BEGIN
    SELECT RAISE(ABORT, 'page_link: append-only');
END;
