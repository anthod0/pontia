use std::{collections::HashMap, future::pending, path::PathBuf, time::Duration};

use pontia_agent_control::AgentEventBroker;
use pontia_bot::{
    conversation::{ConversationService, ConversationUpdate, WorkStatus},
    records::{AvatarColor, AvatarShape, Bot, BotRecordChange},
};
use pontia_cloud_client::{CloudClient, RequestError, saved_token};
use pontia_core::delivery::DeliveryTarget;
use pontia_workflow::WorkflowQueryService;
use serde::Serialize;
use tokio::{
    sync::{broadcast::error::RecvError, watch},
    task::JoinSet,
    time::{Instant, sleep_until},
};
use uuid::Uuid;

const DEBOUNCE: Duration = Duration::from_millis(300);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub(super) struct Reporter {
    pub bots: ConversationService,
    pub events: AgentEventBroker,
    pub workflows: WorkflowQueryService,
    pub home: PathBuf,
    pub origin: String,
    pub device: Uuid,
}

#[derive(PartialEq, Serialize)]
struct Metadata {
    display_name: String,
    description: Option<String>,
    avatar_shape: AvatarShape,
    avatar_color: AvatarColor,
}

impl From<Bot> for Metadata {
    fn from(bot: Bot) -> Self {
        Self {
            display_name: bot.name,
            description: bot.description,
            avatar_shape: bot.avatar_shape,
            avatar_color: bot.avatar_color,
        }
    }
}

fn remote_status(status: WorkStatus) -> &'static str {
    match status {
        WorkStatus::Idle => "idle",
        WorkStatus::Processing | WorkStatus::Working { .. } | WorkStatus::Busy => "processing",
    }
}

impl Reporter {
    pub async fn run(self, mut stop: watch::Receiver<bool>, mut enabled: watch::Receiver<bool>) {
        loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => return,
                ready = enabled.wait_for(|active| *active) => if ready.is_err() { return },
            }
            let mut workers = HashMap::new();
            let mut tasks = JoinSet::new();
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => return,
                change = enabled.wait_for(|active| !*active) => if change.is_err() { return },
                _ = self.run_enabled(&mut workers, &mut tasks) => return,
            }
            tasks.abort_all();
            workers.clear();
        }
    }

    async fn run_enabled(
        &self,
        workers: &mut HashMap<String, watch::Sender<()>>,
        tasks: &mut JoinSet<()>,
    ) {
        let mut records = self.bots.records().subscribe();
        let mut reconcile = true;
        loop {
            if reconcile && let Ok(bots) = self.bots.records().list().await {
                workers.retain(|id, _| bots.iter().any(|bot| &bot.bot_id == id));
                for bot in bots {
                    self.wake(workers, tasks, bot.bot_id);
                }
                reconcile = false;
            }
            tokio::select! {
                _ = tokio::time::sleep(MAX_BACKOFF), if reconcile => {},
                _ = tasks.join_next(), if !tasks.is_empty() => {},
                change = records.recv() => match change {
                    Ok(BotRecordChange::Updated(id)) => self.wake(workers, tasks, id),
                    Ok(BotRecordChange::Deleted(id)) => {
                        if workers.remove(&id).is_none() {
                            let reporter = self.clone();
                            tasks.spawn(async move { reporter.delete(&id).await });
                        }
                    }
                    Err(RecvError::Lagged(_)) => reconcile = true,
                    Err(RecvError::Closed) => return,
                },
            }
        }
    }

    fn wake(
        &self,
        workers: &mut HashMap<String, watch::Sender<()>>,
        tasks: &mut JoinSet<()>,
        id: String,
    ) {
        if let Some(worker) = workers.get(&id) {
            worker.send_replace(());
        } else {
            let (tx, rx) = watch::channel(());
            workers.insert(id.clone(), tx);
            let reporter = self.clone();
            tasks.spawn(async move { reporter.watch_bot(id, rx).await });
        }
    }

    fn client(&self) -> Option<CloudClient> {
        CloudClient::new(self.origin.parse().ok()?, saved_token(&self.home).ok()??).ok()
    }

    async fn delete(&self, id: &str) {
        let mut delay = Duration::from_secs(1);
        loop {
            if let Some(client) = self.client()
                && matches!(
                    client.delete_bot(self.device, id).await,
                    Ok(_) | Err(RequestError::NotFound(_))
                )
            {
                return;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(MAX_BACKOFF);
        }
    }

    async fn watch_bot(&self, id: String, mut record: watch::Receiver<()>) {
        let mut chat = self.bots.subscribe(&id);
        let mut events = self.events.subscribe();
        let mut workflows = self.workflows.subscribe_changes();
        let mut client = self.client();
        let mut sent_reports = SentReports::default();
        let mut deadline = Some(Instant::now() + DEBOUNCE);
        let mut retry_after = Instant::now();
        let mut backoff = Duration::from_secs(1);
        loop {
            tokio::select! {
                changed = record.changed() => {
                    if changed.is_err() {
                        self.delete(&id).await;
                        return;
                    }
                }
                change = chat.recv() => {
                    if matches!(change, Ok(ConversationUpdate::Typing)) {
                        continue;
                    }
                }
                event = events.recv() => {
                    if let Ok(event) = event
                        && !matches!(self.bots.event_update(&id, &event).await, Ok(Some(_))) {
                        continue;
                    }
                }
                change = workflows.recv() => {
                    if let Ok(change) = change {
                        let target = self.workflows.delivery_target(&change.workflow_id).await;
                        if !matches!(target, Ok(Some(DeliveryTarget::Application { application_id, target_id }))
                            if application_id == "bot" && target_id == id) {
                            continue;
                        }
                    }
                }
                _ = wait_until(deadline.map(|at| at.max(retry_after))) => {
                    if client.is_none() {
                        client = self.client();
                    }
                    let sent = match &client {
                        Some(cloud) => sent_reports.sync(self, cloud, &id).await,
                        None => false,
                    };
                    if sent {
                        deadline = None;
                        backoff = Duration::from_secs(1);
                    } else {
                        client = None;
                        retry_after = Instant::now() + backoff;
                        backoff = (backoff * 2).min(MAX_BACKOFF);
                    }
                    continue;
                }
            }
            deadline = Some(Instant::now() + DEBOUNCE);
        }
    }
}

async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

#[derive(Default)]
struct SentReports {
    metadata: Option<Metadata>,
    status: Option<&'static str>,
}

impl SentReports {
    async fn sync(&mut self, reporter: &Reporter, cloud: &CloudClient, id: &str) -> bool {
        let Ok(bot) = reporter.bots.records().get(id).await else {
            return false;
        };
        let Ok(status) = reporter.bots.status(&bot).await else {
            return false;
        };
        let status = remote_status(status);
        let metadata = Metadata::from(bot);
        if self.metadata.as_ref() != Some(&metadata) {
            if cloud
                .update_bot_metadata(reporter.device, id, &metadata)
                .await
                .is_err()
            {
                return false;
            }
            self.metadata = Some(metadata);
        }
        if self.status != Some(status) {
            if cloud
                .update_bot_status(reporter.device, id, status)
                .await
                .is_err()
            {
                return false;
            }
            self.status = Some(status);
        }
        true
    }
}

#[cfg(test)]
#[path = "cowork_reports_tests.rs"]
mod tests;
