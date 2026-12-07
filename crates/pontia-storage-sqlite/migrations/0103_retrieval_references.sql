UPDATE bot_helpers
SET reference = 'retrieval:' || substr(reference, length('helper:') + 1)
WHERE reference IN (
    SELECT application_ref FROM sessions
    WHERE role = 'retrieval' AND application_ref LIKE 'helper:%'
);

UPDATE sessions
SET application_ref = 'retrieval:' || substr(application_ref, length('helper:') + 1)
WHERE role = 'retrieval' AND application_ref LIKE 'helper:%';

ALTER TABLE sessions DROP COLUMN role;
