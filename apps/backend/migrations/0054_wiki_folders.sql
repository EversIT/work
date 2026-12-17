-- A folder is a page that only holds other pages: it has no text of its own, and the tree shows it
-- with the pages below it.
ALTER TABLE pages DROP CONSTRAINT IF EXISTS pages_kind_check;
ALTER TABLE pages ADD CONSTRAINT pages_kind_check CHECK (kind IN ('page', 'blog', 'folder'));
