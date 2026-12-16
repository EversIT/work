-- Pictures and diagrams in a page's text are linked to the page like attachments (that link
-- decides who may read the file), but they are part of the text and not listed as attachments.
ALTER TABLE page_attachments ADD COLUMN inline boolean NOT NULL DEFAULT false;

-- The ones there already: pictures the page or an earlier version of it shows, and the copies
-- draw.io left behind with every save.
UPDATE page_attachments a SET inline = true
  FROM files f
 WHERE f.id = a.file_id
   AND f.content_type IN ('image/png', 'image/jpeg', 'image/gif', 'image/webp')
   AND (f.name = 'diagram.png'
        OR EXISTS (SELECT 1 FROM pages p
                    WHERE p.id = a.page_id AND strpos(p.body::text, a.file_id::text) > 0)
        OR EXISTS (SELECT 1 FROM page_versions v
                    WHERE v.page_id = a.page_id AND strpos(v.body::text, a.file_id::text) > 0));
