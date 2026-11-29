UPDATE sessions
SET runtime_environment = json_set(runtime_environment, '$.PONTIA_BOT_ID',
                                   substr(application_ref, 1, instr(application_ref, ':') - 1))
WHERE application_id = 'bot'
  AND instr(application_ref, ':') > 1
  AND application_ref NOT GLOB 'helper:*'
  AND application_ref NOT GLOB 'dreaming:*';
