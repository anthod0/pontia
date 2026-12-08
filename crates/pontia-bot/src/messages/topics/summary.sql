SELECT t.*, root.kind AS root_kind, root.content AS root_content,
       (SELECT count(*) FROM bot_topic_messages WHERE topic_id = t.id) AS message_count,
       (SELECT count(*) FROM bot_topic_messages tm JOIN bot_todos d ON d.message_id = tm.message_id
        WHERE tm.topic_id = t.id AND d.state = 'open') AS open_todo_count,
       latest.id AS latest_id, latest.kind AS latest_kind, latest.content AS latest_content,
       latest.created_at AS latest_created_at
FROM topic_state t
LEFT JOIN bot_messages root ON root.id = t.root_message_id
LEFT JOIN bot_messages latest ON latest.id = (
    SELECT tm.message_id FROM bot_topic_messages tm JOIN bot_messages m ON m.id = tm.message_id
    WHERE tm.topic_id = t.id AND tm.membership != 'root' AND m.status = 'normal'
    ORDER BY tm.message_timeline_ms DESC, tm.message_id DESC LIMIT 1
)
