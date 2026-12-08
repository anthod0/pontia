ALTER TABLE bot_topics ADD COLUMN summary TEXT
    CHECK (length(trim(summary)) BETWEEN 1 AND 500 AND length(summary) <= 500 AND instr(summary, char(0)) = 0);
ALTER TABLE bot_topics ADD COLUMN summary_updated_at TEXT;
