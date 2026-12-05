use pontia_cloud_client::{CloudClient, saved_token};
use serde::Deserialize;
use std::{path::PathBuf, time::Duration};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Deserialize)]
struct Heartbeat {
    heartbeat_secs: std::num::NonZeroU32,
}

async fn report(client: &CloudClient, device_id: Uuid) -> Option<Duration> {
    let path = format!("/api/remote/cowork/devices/{device_id}/heartbeat");
    let response = client.post_json(&path, &()).await.ok()?;
    let heartbeat = response.json::<Heartbeat>().await.ok()?;
    Some(Duration::from_secs(heartbeat.heartbeat_secs.get().into()))
}

pub(super) async fn run(
    connected: watch::Receiver<bool>,
    enabled: watch::Receiver<bool>,
    home: PathBuf,
    origin: String,
    device_id: Uuid,
) {
    schedule(connected, enabled, || async {
        let token = saved_token(&home).ok()??;
        let client = CloudClient::new(origin.parse().ok()?, token).ok()?;
        report(&client, device_id).await
    })
    .await;
}

async fn schedule<F: Future<Output = Option<Duration>>>(
    mut connected: watch::Receiver<bool>,
    mut enabled: watch::Receiver<bool>,
    mut report: impl FnMut() -> F,
) {
    loop {
        let online = *connected.borrow_and_update();
        let active = *enabled.borrow_and_update();
        tokio::select! {
            biased;
            changed = enabled.wait_for(|value| *value != active) => if changed.is_err() { return },
            changed = connected.wait_for(|value| *value != online) => if changed.is_err() { return },
            _ = async {
                let interval = report().await.unwrap_or(Duration::from_secs(300));
                tokio::time::sleep(interval).await;
            }, if online && active => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use tokio::sync::mpsc;

    #[tokio::test(start_paused = true)]
    async fn follows_server_interval_backs_off_and_resumes_on_reconnect() {
        let (online, state) = watch::channel(false);
        let (sent, mut calls) = mpsc::unbounded_channel();
        let (_enabled, enabled) = watch::channel(true);
        let task = tokio::spawn(async move {
            let mut intervals = [Some(Duration::from_secs(60)), None].into_iter();
            schedule(state, enabled, || {
                sent.send(()).unwrap();
                std::future::ready(intervals.next().flatten())
            })
            .await;
        });
        tokio::time::advance(Duration::from_secs(600)).await;
        assert!(calls.try_recv().is_err());
        online.send(true).unwrap();
        calls.recv().await.unwrap();
        for delay in [60, 300] {
            tokio::time::advance(Duration::from_secs(delay - 1)).await;
            tokio::task::yield_now().await;
            assert!(calls.try_recv().is_err());
            tokio::time::advance(Duration::from_secs(1)).await;
            let deadline = tokio::time::Instant::now();
            calls.recv().await.unwrap();
            assert_eq!(deadline.elapsed(), Duration::ZERO);
        }
        online.send(false).unwrap();
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(600)).await;
        assert!(calls.try_recv().is_err());
        online.send(true).unwrap();
        let before = tokio::time::Instant::now();
        calls.recv().await.unwrap();
        assert_eq!(before.elapsed(), Duration::ZERO);
        drop(online);
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn disabled_heartbeat_cancels_in_flight_and_resumes_immediately() {
        let (_online, connected) = watch::channel(true);
        let (toggle, enabled) = watch::channel(false);
        let (started, mut requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(schedule(connected, enabled, move || {
            let (response, pending) = tokio::sync::oneshot::channel();
            started.send(response).unwrap();
            async move { pending.await.unwrap() }
        }));
        tokio::time::advance(Duration::from_secs(600)).await;
        assert!(requests.try_recv().is_err());
        toggle.send(true).unwrap();
        let mut in_flight = requests.recv().await.unwrap();
        toggle.send(false).unwrap();
        in_flight.closed().await;
        tokio::time::advance(Duration::from_secs(600)).await;
        assert!(requests.try_recv().is_err());
        let before = tokio::time::Instant::now();
        toggle.send(true).unwrap();
        let _resumed = requests.recv().await.unwrap();
        assert_eq!(before.elapsed(), Duration::ZERO);
        drop(toggle);
        task.await.unwrap();
    }

    #[tokio::test]
    async fn posts_authenticated_heartbeat_and_isolates_http_and_transport_failures() {
        let device = Uuid::now_v7();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route(
            &format!("/api/remote/cowork/devices/{device}/heartbeat"),
            post(|headers: HeaderMap| async move {
                let auth = headers["authorization"].to_str().unwrap();
                let code = auth.strip_prefix("Bearer ").unwrap().parse().unwrap();
                (StatusCode::from_u16(code).unwrap(), Json(serde_json::json!({"heartbeat_secs": 60, "lease_ttl_secs": 180, "active": true})))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for code in [200, 401, 404, 429] {
            let client = CloudClient::new(origin.parse().unwrap(), code.to_string()).unwrap();
            assert_eq!(
                report(&client, device).await,
                (code == 200).then(|| Duration::from_secs(60))
            );
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        let client = CloudClient::new(origin.parse().unwrap(), "200".into()).unwrap();
        assert_eq!(report(&client, device).await, None);
    }
}
