use pontia_cloud_client::{CloudClient, saved_token};
use std::{path::PathBuf, time::Duration};
use tokio::sync::watch;
use uuid::Uuid;

pub(super) async fn run(
    connected: watch::Receiver<bool>,
    enabled: watch::Receiver<bool>,
    home: PathBuf,
    origin: String,
    device_id: Uuid,
    bindings: watch::Sender<Vec<String>>,
) {
    schedule(connected, enabled, &bindings, || async {
        let token = saved_token(&home).ok()??;
        let client = CloudClient::new(origin.parse().ok()?, token).ok()?;
        client.heartbeat(device_id).await.ok()
    })
    .await;
}

async fn schedule<F: Future<Output = Option<pontia_cloud_client::cowork::DeviceHeartbeat>>>(
    mut connected: watch::Receiver<bool>,
    mut enabled: watch::Receiver<bool>,
    bindings: &watch::Sender<Vec<String>>,
    mut report: impl FnMut() -> F,
) {
    let delays = [5, 15, 30, 60, 300];
    let mut failures = 0;
    loop {
        let online = *connected.borrow_and_update();
        let active = *enabled.borrow_and_update();
        if !online || !active {
            failures = 0;
            bindings.send_replace(Vec::new());
        }
        tokio::select! {
            biased;
            changed = enabled.wait_for(|value| *value != active) => if changed.is_err() { return },
            changed = connected.wait_for(|value| *value != online) => if changed.is_err() { return },
            _ = async {
                let secs = if let Some(heartbeat) = report().await {
                    bindings.send_replace(heartbeat.bound_local_bot_ids);
                    failures = 0;
                    u64::from(heartbeat.heartbeat_secs.get())
                } else {
                    let delay = delays[failures];
                    failures = (failures + 1).min(delays.len()-1);
                    delay
                };
                let interval = Duration::from_secs(secs);
                tokio::time::sleep(interval).await;
            }, if online && active => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test(start_paused = true)]
    async fn follows_server_interval_backs_off_and_resumes_on_reconnect() {
        let (online, state) = watch::channel(false);
        let (sent, mut calls) = mpsc::unbounded_channel();
        let (_enabled, enabled) = watch::channel(true);
        let (bindings, snapshot) = watch::channel(Vec::new());
        let task = tokio::spawn(async move {
            let heartbeat = serde_json::from_value(
                serde_json::json!({"heartbeat_secs":60,"bound_local_bot_ids":["bot"]}),
            )
            .unwrap();
            let mut intervals = [Some(heartbeat), None].into_iter();
            schedule(state, enabled, &bindings, || {
                sent.send(()).unwrap();
                std::future::ready(intervals.next().flatten())
            })
            .await;
        });
        tokio::time::advance(Duration::from_secs(600)).await;
        assert!(calls.try_recv().is_err());
        online.send(true).unwrap();
        calls.recv().await.unwrap();
        assert_eq!(*snapshot.borrow(), ["bot"]);
        for delay in [60, 5, 15, 30, 60, 300, 300] {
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
        assert!(snapshot.borrow().is_empty());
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
        let task = tokio::spawn(async move {
            schedule(
                connected,
                enabled,
                &watch::channel(Vec::new()).0,
                move || {
                    let (response, pending) = tokio::sync::oneshot::channel();
                    started.send(response).unwrap();
                    async move { pending.await.unwrap() }
                },
            )
            .await
        });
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
}
