ALTER TABLE bot_helpers ADD COLUMN initiator_topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE;
UPDATE bot_helpers AS h SET initiator_topic_id = (
    SELECT t.id FROM sessions s JOIN bot_topics t ON t.bot_id=h.bot_id
    WHERE s.session_id=h.initiator_topic_session_id AND s.application_id='bot'
      AND (s.application_ref=t.session_ref OR
           substr(s.application_ref,1,length('topic:'||t.bot_id||':'||t.id||':'))='topic:'||t.bot_id||':'||t.id||':')
) WHERE initiator_topic_session_id IS NOT NULL;
ALTER TABLE bot_helpers DROP COLUMN initiator_topic_session_id;

UPDATE workflows AS w SET target_kind='application', target_application_id='bot_topic', target_id=t.bot_id||':'||t.id
FROM sessions s JOIN bot_topics t
  ON s.application_ref=t.session_ref OR
     substr(s.application_ref,1,length('topic:'||t.bot_id||':'||t.id||':'))='topic:'||t.bot_id||':'||t.id||':'
WHERE w.target_kind='session' AND w.target_id=s.session_id AND s.application_id='bot';

ALTER TABLE bot_topics ADD COLUMN idle_since TEXT;
ALTER TABLE bot_topics ADD COLUMN idle_turn_id TEXT;
ALTER TABLE bot_topics ADD COLUMN config_changed INTEGER NOT NULL DEFAULT 0;
