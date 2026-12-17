mod worker;
use crate::{source::EmittedEvent, *};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

#[derive(PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PushStatus {
    Pong,
    Ignored,
    Duplicate,
    Suppressed,
    Accepted,
}

pub(crate) async fn record_push(
    tx: &mut sqlx::SqliteConnection,
    row: &TriggerRow,
    now: Timestamp,
    key: Option<String>,
    summary: String,
    render: impl FnOnce() -> (usize, String),
) -> Result<PushStatus> {
    let id = &row.trigger_id;
    let at = stamp(now);
    // Suppression aggregates many delivery keys into a single event.
    let fingerprint = key.as_ref().map(|k| hex::encode(Sha256::digest(k)));
    let suppressed = row.source_state["suppressed_keys"].as_array();
    let seen_suppressed =
        suppressed.is_some_and(|keys| keys.iter().any(|v| v.as_str() == fingerprint.as_deref()));
    if let Some(k) = &key
        && (seen_suppressed
            || sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM trigger_events WHERE trigger_id=? AND dedup_key=?)",
            )
            .bind(id)
            .bind(k)
            .fetch_one(&mut *tx)
            .await?)
    {
        return Ok(PushStatus::Duplicate);
    }
    let cooling = row.cooldown_until.as_ref().filter(|until| *until > &at);
    if cooling.is_some()
        && let Some(hash) = fingerprint
    {
        let mut keys = suppressed.cloned().unwrap_or_default();
        keys.push(Value::String(hash));
        keys.drain(..keys.len().saturating_sub(500));
        sqlx::query(
            "UPDATE triggers SET source_state=json_set(source_state,'$.suppressed_keys',json(?))
                 WHERE trigger_id=?",
        )
        .bind(Json(keys))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    let (metadata_len, text) = render();
    let emitted = EmittedEvent {
        kind: if cooling.is_some() {
            "suppressed"
        } else {
            "fired"
        },
        dedup_key: cooling.map(|t| format!("suppressed:{t}")).or(key),
        summary,
        payload: json!({"metadata_len":metadata_len,"text":text,"version":row.target_version}),
        raw_body: text,
        starts_cooldown: cooling.is_none(),
    };
    repository::record(tx, row, now, &emitted).await?;
    if emitted.starts_cooldown {
        let until = (row.cooldown_sec > 0)
            .then(|| stamp(now + Duration::from_secs(row.cooldown_sec.into())));
        sqlx::query("UPDATE triggers SET last_triggered_at=?,cooldown_until=? WHERE trigger_id=?")
            .bind(at)
            .bind(until)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    Ok(if cooling.is_some() {
        PushStatus::Suppressed
    } else {
        PushStatus::Accepted
    })
}
