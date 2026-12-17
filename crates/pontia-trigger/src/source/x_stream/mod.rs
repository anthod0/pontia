use super::*;
use reqwest::{Client, Response};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{LazyLock, Mutex, Weak},
    time::Duration,
};
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Instant, sleep},
};

#[cfg(test)]
mod tests;

pub(crate) struct Provider;

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Config {
    secret_name: String,
    rule: String,
}

#[derive(Deserialize, Serialize)]
struct Post {
    id: String,
    text: String,
    author_id: String,
    created_at: String,
}

impl Post {
    fn render(&self) -> (usize, String) {
        let mut body = format!(
            "X post · https://x.com/i/status/{}\nAuthor ID: {}\nPosted: {}\n",
            self.id, self.author_id, self.created_at
        );
        let len = body.len();
        body.push_str(&self.text);
        (len, body)
    }
}

impl SourceProvider for Provider {
    fn kind(&self) -> &'static str {
        "x_stream"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Push
    }
    fn default_cooldown_sec(&self) -> u32 {
        0
    }
    fn normalize_config<'a>(
        &'a self,
        raw: &'a Value,
        ctx: &'a ConfigContext<'a>,
    ) -> Task<'a, Value> {
        Box::pin(async move {
            let invalid = || Error::Domain("invalid X stream configuration".into());
            let mut cfg: Config = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
            cfg.rule = cfg.rule.trim().into();
            if cfg.rule.is_empty() {
                return Err(invalid());
            }
            let missing = || Error::Domain("secret unavailable".into());
            if !ctx.secrets.ok_or_else(missing)?.exists(&cfg.secret_name)? {
                return Err(missing());
            }
            Ok(json!(cfg))
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("X stream is push only".into())) })
    }
    fn dry_run<'a>(&'a self, _: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async {
            let post = Post {
                id: "1234567890".into(),
                text: "A sample post about Pontia".into(),
                author_id: "12345".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
            };
            let (len, text) = post.render();
            Ok(DryRunResult {
                evaluation: json!({"data":post,"metadata_len":len,"text":text}),
                raw_body: text,
            })
        })
    }
    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent> {
        Box::pin(async move {
            let payload = ctx
                .evaluation
                .ok_or_else(|| Error::Domain("missing preview".into()))?;
            Ok(EmittedEvent {
                kind: "test",
                dedup_key: None,
                summary: "X test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}

type Rules = HashMap<String, Config>;
const STREAM: &str = "https://api.x.com/2/tweets/search/stream";

impl TriggerService {
    pub(crate) async fn run_x_streams(self, shutdown: watch::Receiver<bool>) {
        self.streams_at(STREAM, shutdown).await
    }

    async fn streams_at(self, url: &str, mut shutdown: watch::Receiver<bool>) {
        let Some(store) = self.secrets.as_ref() else {
            return;
        };
        let mut startup = true;
        let mut subscriptions: HashMap<String, watch::Sender<Rules>> = HashMap::new();
        let mut jobs = JoinSet::new();
        let client = Client::builder()
            .read_timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        while !*shutdown.borrow() {
            let rows = sqlx::query_as::<_, (String, Json<Config>, bool)>(
                "SELECT trigger_id, source_config, enabled FROM triggers
                 WHERE (enabled=1 OR ?) AND source_kind='x_stream'",
            )
            .bind(startup)
            .fetch_all(&self.db)
            .await;
            match rows {
                Err(e) => tracing::warn!(%e,"X trigger scan failed"),
                Ok(rows) => {
                    let mut groups: HashMap<String, Rules> = HashMap::new();
                    let mut paused: HashMap<String, HashSet<String>> = HashMap::new();
                    startup = false;
                    for (id, Json(cfg), enabled) in rows {
                        let token = store
                            .read_secret(&cfg.secret_name)
                            .ok()
                            .and_then(|bytes| String::from_utf8(bytes).ok())
                            .filter(|s| !s.trim().is_empty());
                        let Some(token) = token else {
                            tracing::warn!(%id, "X token unavailable");
                            // A transient read failure must not revoke a live rule.
                            if let Some((token, _)) = subscriptions.iter().find(|(_, tx)| {
                                tx.borrow()
                                    .get(&id)
                                    .is_some_and(|old| old.secret_name == cfg.secret_name)
                            }) {
                                groups.entry(token.clone()).or_default().insert(id, cfg);
                            }
                            continue;
                        };
                        let token = token.trim().to_owned();
                        let group = groups.entry(token.clone()).or_default();
                        if enabled {
                            group.insert(id, cfg);
                        } else {
                            paused.entry(token).or_default().insert(id);
                        }
                    }
                    subscriptions.retain(|token, tx| {
                        if tx.is_closed() {
                            return false;
                        }
                        let rules = groups.remove(token).unwrap_or_default();
                        tx.send_if_modified(|old| {
                            if *old == rules {
                                return false;
                            }
                            *old = rules;
                            true
                        });
                        true
                    });
                    for (token, rules) in groups {
                        let (tx, rx) = watch::channel(rules);
                        let owned = paused.remove(&token).unwrap_or_default();
                        subscriptions.insert(token.clone(), tx);
                        let service = self.clone();
                        let client = client.clone();
                        let url = url.to_owned();
                        jobs.spawn(async move {
                            service.session(client, &url, &token, rx, owned).await
                        });
                    }
                }
            }
            while let Some(result) = jobs.try_join_next() {
                if let Err(e) = result {
                    tracing::warn!(%e,"X session failed")
                }
            }
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = sleep(Duration::from_secs(2)) => {}
            }
        }
    }

    async fn session(
        &self,
        client: Client,
        url: &str,
        token: &str,
        mut rx: watch::Receiver<Rules>,
        mut managed: HashSet<String>,
    ) {
        // Serialize overlapping engine lifetimes, including cancellation during restart.
        type Lock = tokio::sync::Mutex<()>;
        static LOCKS: LazyLock<Mutex<HashMap<String, Weak<Lock>>>> =
            LazyLock::new(Default::default);
        let lock = {
            let mut locks = LOCKS.lock().unwrap();
            locks.retain(|_, v| v.strong_count() > 0);
            let lock = locks.get(token).and_then(Weak::upgrade).unwrap_or_default();
            locks.insert(token.into(), Arc::downgrade(&lock));
            lock
        };
        let _guard = lock.lock().await;
        let api = Api { client, url, token };
        let mut retry = Backoff::default();
        let (confirmed, active) = watch::channel(Rules::new());
        let stream = self.listen(&api, active);
        tokio::pin!(stream);
        let mut connected = false;
        loop {
            let rules = rx.borrow_and_update().clone();
            managed.extend(rules.keys().cloned());
            let result = tokio::select! {
                result = api.sync(&rules, &managed, &confirmed) => result,
                _ = &mut stream, if connected => return,
            };
            connected |= !confirmed.borrow().is_empty();
            let rejected = matches!(result, Err(Disconnect::Rejected));
            let wait = match result {
                Ok(()) if rules.is_empty() => return,
                Ok(()) => {
                    retry = Backoff::default();
                    None
                }
                Err(reason) => {
                    let delay = retry.next(reason);
                    tracing::warn!(?delay, "X rule sync failed");
                    Some(delay)
                }
            };
            tokio::select! {
                result = rx.changed(), if wait.is_none() || rejected => if result.is_err() {return},
                _ = sleep(wait.unwrap_or_default()), if wait.is_some() => {},
                _ = &mut stream, if connected => return,
            }
        }
    }

    async fn listen(&self, api: &Api<'_>, rx: watch::Receiver<Rules>) {
        let mut recent = VecDeque::new();
        let mut retry = Backoff::default();
        loop {
            let reason = match api
                .client
                .get(format!("{}?tweet.fields=created_at,author_id", api.url))
                .bearer_auth(api.token)
                .send()
                .await
            {
                Err(_) => Disconnect::Tcp,
                Ok(resp) if !resp.status().is_success() => http_error(&resp),
                Ok(mut resp) => {
                    let mut buf = Vec::new();
                    'read: loop {
                        let Ok(Some(chunk)) = resp.chunk().await else {
                            break Disconnect::Tcp;
                        };
                        buf.extend_from_slice(&chunk);
                        while let Some(end) = buf.iter().position(|b| *b == b'\n') {
                            let line: Vec<_> = buf.drain(..=end).collect();
                            retry = Backoff::default();
                            if line.iter().all(u8::is_ascii_whitespace) {
                                continue;
                            }
                            let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                                continue;
                            };
                            if msg["errors"].as_array().is_some_and(|errors| {
                                errors.iter().any(|e| {
                                    e["type"]
                                        .as_str()
                                        .is_some_and(|t| t.ends_with("operational-disconnect"))
                                })
                            }) {
                                break 'read Disconnect::Operational;
                            }
                            let Ok(post) = serde_json::from_value::<Post>(msg["data"].clone())
                            else {
                                continue;
                            };
                            let now = Instant::now();
                            while recent.front().is_some_and(|(at, _)| {
                                now.duration_since(*at) > Duration::from_secs(600)
                            }) {
                                recent.pop_front();
                            }
                            if recent.iter().any(|(_, id)| id == &post.id) {
                                continue;
                            }
                            let rules = rx.borrow().clone();
                            for rule in msg["matching_rules"].as_array().into_iter().flatten() {
                                if let Some(id) = rule["tag"].as_str()
                                    && let Some(cfg) = rules.get(id)
                                    && let Err(e) = self.accept_post(id, cfg, &post).await
                                {
                                    tracing::warn!(%e,%id,"X post ingestion failed")
                                }
                            }
                            if recent.len() == 4096 {
                                recent.pop_front();
                            }
                            recent.push_back((now, post.id));
                        }
                    }
                }
            };
            sleep(retry.next(reason)).await;
        }
    }

    async fn accept_post(&self, id: &str, cfg: &Config, post: &Post) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let row: TriggerRow = repository::get(&mut tx, id).await?;
        if row.enabled && row.source_kind == "x_stream" && row.source_config.0 == json!(cfg) {
            webhook::ingress::record_push(
                &mut tx,
                &row,
                Timestamp::now(),
                Some(post.id.clone()),
                format!("X post {}", post.id),
                || post.render(),
            )
            .await?;
            tx.commit().await?;
            self.runtime.webhook.notify_one();
        }
        Ok(())
    }
}

struct Api<'a> {
    client: Client,
    url: &'a str,
    token: &'a str,
}

impl Api<'_> {
    async fn request(&self, body: Option<Value>) -> std::result::Result<Value, Disconnect> {
        let url = format!("{}/rules", self.url);
        let req = match body {
            Some(v) => self.client.post(url).json(&v),
            None => self.client.get(url),
        };
        let resp = req
            .bearer_auth(self.token)
            .send()
            .await
            .map_err(|_| Disconnect::Tcp)?;
        if matches!(resp.status().as_u16(), 400 | 422) {
            return Err(Disconnect::Rejected);
        }
        if !resp.status().is_success() {
            return Err(http_error(&resp));
        }
        let value: Value = resp.json().await.map_err(|_| Disconnect::Http)?;
        if value["errors"].as_array().is_some_and(|e| !e.is_empty()) {
            return Err(Disconnect::Rejected);
        }
        Ok(value)
    }
    async fn sync(
        &self,
        rules: &Rules,
        managed: &HashSet<String>,
        confirmed: &watch::Sender<Rules>,
    ) -> std::result::Result<(), Disconnect> {
        let current = self.request(None).await?;
        let mut delete = vec![];
        let mut add = rules.clone();
        for rule in current["data"].as_array().into_iter().flatten() {
            let Some(tag) = rule["tag"].as_str() else {
                continue;
            };
            if !managed.contains(tag) {
                continue;
            }
            if add.get(tag).is_some_and(|cfg| cfg.rule == rule["value"]) {
                add.remove(tag);
            } else {
                delete.push(&rule["id"]);
            }
        }
        if !delete.is_empty() {
            self.request(Some(json!({"delete":{"ids":delete}}))).await?;
        }
        let mut active = rules.clone();
        active.retain(|tag, _| !add.contains_key(tag));
        confirmed.send_replace(active);
        // Isolate invalid expressions so other triggers on this app keep working.
        let mut rejected = false;
        for (tag, cfg) in add {
            match self
                .request(Some(json!({"add":[{"tag":tag,"value":cfg.rule}]})))
                .await
            {
                Ok(_) => confirmed.send_modify(|active| {
                    active.insert(tag, cfg);
                }),
                Err(Disconnect::Rejected) => {
                    tracing::warn!(%tag, "X rejected stream rule");
                    rejected = true;
                }
                Err(reason) => return Err(reason),
            }
        }
        if rejected {
            Err(Disconnect::Rejected)
        } else {
            Ok(())
        }
    }
}

enum Disconnect {
    Operational,
    Tcp,
    Http,
    Rejected,
    Limited(u64),
}
fn http_error(resp: &Response) -> Disconnect {
    if resp.status() != 429 {
        return Disconnect::Http;
    }
    let seconds = |key: &str| {
        resp.headers()
            .get(key)
            .and_then(|s| s.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or_default()
    };
    Disconnect::Limited(
        seconds("retry-after")
            .max(seconds("x-rate-limit-reset").saturating_sub(Timestamp::now().as_second() as u64)),
    )
}

#[derive(Default)]
struct Backoff {
    tcp: u64,
    http: u64,
    limited: u64,
}
impl Backoff {
    fn next(&mut self, reason: Disconnect) -> Duration {
        match reason {
            Disconnect::Operational => Duration::ZERO,
            Disconnect::Tcp => {
                self.tcp = (self.tcp + 250).min(16000);
                Duration::from_millis(self.tcp)
            }
            Disconnect::Rejected | Disconnect::Http => {
                self.http = (self.http * 2).clamp(5, 320);
                Duration::from_secs(self.http)
            }
            Disconnect::Limited(min) => {
                self.limited = (self.limited * 2).clamp(60, 3600);
                Duration::from_secs(self.limited.max(min))
            }
        }
    }
}
