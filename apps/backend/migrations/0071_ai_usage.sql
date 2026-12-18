-- What the language model has been asked, summed per day and model: requests and the tokens
-- the model counted (or, when it does not say, an estimate of about four characters a token).
-- Shown to instance admins next to the model setting. No text is stored here.
CREATE TABLE ai_usage (
    day               date    NOT NULL,
    model             text    NOT NULL,
    requests          bigint  NOT NULL DEFAULT 0,
    prompt_tokens     bigint  NOT NULL DEFAULT 0,
    completion_tokens bigint  NOT NULL DEFAULT 0,
    PRIMARY KEY (day, model)
);
