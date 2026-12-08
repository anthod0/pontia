ALTER TABLE schedules ADD COLUMN delivery_topic_id TEXT CHECK (delivery_topic_id IS NULL OR (delivery_target_kind = 'bot' AND length(trim(delivery_topic_id)) > 0));
CREATE INDEX idx_schedules_delivery_topic ON schedules(delivery_target_id, delivery_topic_id) WHERE delivery_topic_id IS NOT NULL;
