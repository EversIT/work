-- As in Confluence, every file of a page is listed under its attachments, pictures and diagrams
-- too, so nothing tells them apart any more.
ALTER TABLE page_attachments DROP COLUMN inline;
