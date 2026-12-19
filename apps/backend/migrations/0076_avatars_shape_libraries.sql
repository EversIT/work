-- Own profile pictures live next to the logos: owner kind `user`.
ALTER TABLE logos DROP CONSTRAINT logos_owner_kind_check;
ALTER TABLE logos ADD CONSTRAINT logos_owner_kind_check
    CHECK (owner_kind IN ('list', 'space', 'wiki_space', 'user'));
CREATE TRIGGER users_drop_logo AFTER DELETE ON users FOR EACH ROW EXECUTE FUNCTION drop_logo('user');

-- Shape libraries an admin adds to the diagram editor (draw.io's `<mxlibrary>` files), for everybody.
CREATE TABLE shape_libraries (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    xml         text NOT NULL CHECK (char_length(xml) BETWEEN 1 AND 2097152),
    shapes      integer NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL
);
