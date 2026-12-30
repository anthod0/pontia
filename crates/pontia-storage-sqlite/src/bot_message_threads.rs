use std::collections::HashMap;

use sqlx::SqliteConnection;

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

pub(super) async fn backfill(conn: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    // Filter edges before union so an imported topic root cannot bridge scopes.
    // CROSS JOIN keeps SQLite from pairing all messages in a scope before checking links.
    let edges: Vec<(String, String)> = sqlx::query_as(
        "WITH scopes AS MATERIALIZED (
            SELECT m.id, m.bot_id, (SELECT topic_id FROM bot_topic_messages
                WHERE message_id=m.id AND membership='reply' LIMIT 1) AS topic
            FROM bot_messages m
        )
        SELECT a.id, b.id FROM bot_message_links l
        CROSS JOIN scopes a ON a.id=l.message_id
        CROSS JOIN scopes b ON b.id=l.target_id
        WHERE a.id != b.id AND a.bot_id=b.bot_id AND a.topic IS b.topic",
    )
    .fetch_all(&mut *conn)
    .await?;
    // Only endpoints of valid, non-self edges can belong to non-singleton components.
    let mut indices = HashMap::new();
    for (a, b) in &edges {
        for id in [a, b] {
            let next = indices.len();
            indices.entry(id).or_insert(next);
        }
    }
    let mut parent: Vec<_> = (0..indices.len()).collect();
    let mut sizes = vec![1usize; indices.len()];
    for (a, b) in &edges {
        let mut x = root(&mut parent, indices[a]);
        let mut y = root(&mut parent, indices[b]);
        if x != y {
            if sizes[x] < sizes[y] {
                std::mem::swap(&mut x, &mut y);
            }
            parent[y] = x;
            sizes[x] += sizes[y];
        }
    }
    sqlx::query(
        "CREATE TEMP TABLE _thread_backfill(id TEXT PRIMARY KEY NOT NULL, thread_id TEXT NOT NULL)",
    )
    .execute(&mut *conn)
    .await?;
    let mut keys = HashMap::new();
    for (id, i) in indices {
        let key = keys
            .entry(root(&mut parent, i))
            .or_insert_with(|| format!("bthr_{}", uuid::Uuid::now_v7()));
        sqlx::query("INSERT INTO _thread_backfill VALUES (?,?)")
            .bind(id)
            .bind(key.as_str())
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}
