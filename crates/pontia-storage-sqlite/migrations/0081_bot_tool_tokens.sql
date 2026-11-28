ALTER TABLE bots ADD COLUMN tool_token TEXT NOT NULL DEFAULT '';
UPDATE bots SET tool_token = lower(hex(randomblob(32)));

-- Older device-wide Dreaming rounds did not record the Bot that supplied their profile.
-- Bind them to the Bot that would host the round when resuming this database.
UPDATE sessions
SET application_ref = 'dreaming:' || (SELECT bot_id FROM bots ORDER BY created_at, bot_id LIMIT 1)
                      || ':' || substr(application_ref, length('dreaming:') + 1)
WHERE application_id = 'bot' AND application_ref GLOB 'dreaming:*'
  AND (credential_env IS NULL OR credential_env = 'PONTIA_BOT_TOOL_TOKEN') AND EXISTS (SELECT 1 FROM bots);

UPDATE sessions
SET runtime_environment = json_set(runtime_environment, '$.PONTIA_BOT_TOOL_TOKEN', bots.tool_token),
    metadata = json_remove(metadata, '$.PONTIA_BOT_TOOL_TOKEN'),
    credential_env = NULL, credential_sha256 = NULL
FROM bots
WHERE application_id = 'bot' AND (credential_env IS NULL OR credential_env = 'PONTIA_BOT_TOOL_TOKEN')
  AND (instr(application_ref, bots.bot_id || ':') = 1
       OR instr(application_ref, 'helper:' || bots.bot_id || ':') = 1
       OR instr(application_ref, 'dreaming:' || bots.bot_id || ':') = 1);
