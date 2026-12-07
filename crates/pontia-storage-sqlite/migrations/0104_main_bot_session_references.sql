UPDATE sessions
SET application_ref = 'main:' || application_ref
WHERE application_id = 'bot'
  AND application_ref NOT GLOB 'main:*'
  AND application_ref NOT GLOB 'helper:*'
  AND application_ref NOT GLOB 'retrieval:*'
  AND application_ref NOT GLOB 'dreaming:*';
