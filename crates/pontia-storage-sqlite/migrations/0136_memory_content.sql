DROP TABLE bot_memory_keywords;
ALTER TABLE bot_memories DROP COLUMN keywords;
CREATE VIRTUAL TABLE bot_memory_fts USING fts5(content, tokenize = 'ascii');
