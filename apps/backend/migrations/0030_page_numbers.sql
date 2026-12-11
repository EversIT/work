-- Pages get a number within their space, as issues have within their workspace, so addresses read
-- /wiki/spaces/ENG/pages/12/title instead of carrying a UUID. Pages never change space.
ALTER TABLE wiki_spaces ADD COLUMN next_page_number integer NOT NULL DEFAULT 1;
ALTER TABLE pages ADD COLUMN number integer;

UPDATE pages p SET number = n.rn
  FROM (SELECT id, row_number() OVER (PARTITION BY space_id ORDER BY created_at, id) AS rn FROM pages) n
 WHERE n.id = p.id;
UPDATE wiki_spaces ws SET next_page_number = COALESCE((SELECT max(number) FROM pages WHERE space_id = ws.id), 0) + 1;

ALTER TABLE pages ALTER COLUMN number SET NOT NULL;
CREATE UNIQUE INDEX pages_space_number_key ON pages(space_id, number);

-- Every insert draws the next number of its space; the row lock on the space keeps them unique.
CREATE FUNCTION pages_assign_number() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE wiki_spaces SET next_page_number = next_page_number + 1
     WHERE id = NEW.space_id
    RETURNING next_page_number - 1 INTO NEW.number;
    RETURN NEW;
END $$;
CREATE TRIGGER pages_number BEFORE INSERT ON pages FOR EACH ROW EXECUTE FUNCTION pages_assign_number();
