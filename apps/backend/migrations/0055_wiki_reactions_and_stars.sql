-- Reactions to a page (an emoji from a short list, once per person) and the pages people starred.
CREATE TABLE page_reactions (
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    emoji      text NOT NULL CHECK (char_length(emoji) BETWEEN 1 AND 16),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (page_id, user_id, emoji)
);

CREATE TABLE page_stars (
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, page_id)
);
CREATE INDEX page_stars_page_idx ON page_stars(page_id);
