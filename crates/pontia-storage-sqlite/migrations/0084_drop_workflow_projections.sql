DROP TRIGGER sessions_revision_insert;
DROP TRIGGER sessions_revision_update;
DROP TRIGGER sessions_revision_delete;
DROP TRIGGER turns_revision_insert;
DROP TRIGGER turns_revision_update;
DROP TRIGGER turns_revision_delete;
DROP TRIGGER session_runtimes_revision_insert;
DROP TRIGGER session_runtimes_revision_update;
DROP TRIGGER session_runtimes_revision_delete;
DROP TRIGGER agent_bindings_revision_insert;
DROP TRIGGER agent_bindings_revision_update;
DROP TRIGGER agent_bindings_revision_delete;
DROP TRIGGER inbox_messages_revision_insert;
DROP TRIGGER inbox_messages_revision_delete;

DROP TABLE workflow_session_snapshots;
DROP TABLE workflow_turn_snapshots;
DROP TABLE workflow_agent_events;
DROP TABLE control_state_revision;

UPDATE event_subscriptions SET subscriber_id = 'workflow.lifecycle' WHERE subscriber_id = 'workflow.projection';
