UPDATE events SET payload = json_set(payload, '$.mode', 'memory')
WHERE event_type = 'session.created' AND json_extract(payload, '$.mode') = 'restricted';

ALTER TABLE workflows RENAME COLUMN session_mode TO previous_mode;
ALTER TABLE workflows ADD COLUMN session_mode TEXT
    CHECK (session_mode IS NULL OR session_mode IN ('default', 'yolo'));
UPDATE workflows SET session_mode = CASE previous_mode
    WHEN 'restricted' THEN 'default'
    ELSE previous_mode
END;
ALTER TABLE workflows DROP COLUMN previous_mode;
