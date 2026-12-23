use crate::{
    engine::Runtime,
    repository::*,
    sampler::{HostLoadSampler, LoadSampler},
    source::{ConfigContext, SourceRegistry, SystemLoadProvider},
    *,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct TriggerService {
    pub(crate) changes: tokio::sync::broadcast::Sender<DeliveryTarget>,
    pub(crate) db: SqlitePool,
    pub(crate) expected_target: Option<(String, i64)>,
    pub(crate) runtime: Arc<Runtime>,
    pub(crate) secrets: Option<Arc<dyn TriggerSecretStore>>,
    pub(crate) routes: Option<Arc<dyn WebhookRoutes>>,
    pub(crate) edge_online: Option<tokio::sync::watch::Receiver<bool>>,
    pub(crate) sources: Arc<SourceRegistry>,
}

fn validate(name: &str, note: &ActionConfig, cooldown: u32) -> Result<()> {
    if name.trim().is_empty()
        || name.chars().count() > 120
        || note.note.as_ref().is_some_and(|n| n.chars().count() > 1000)
        || cooldown > 86400
    {
        return Err(Error::Domain(
            "invalid trigger name, note, interval or cooldown".into(),
        ));
    }
    Ok(())
}

fn next_check(enabled: bool, interval: Option<u32>) -> Option<String> {
    (enabled && interval.is_some()).then(|| stamp(Timestamp::now()))
}

impl TriggerService {
    pub fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<DeliveryTarget> {
        self.changes.subscribe()
    }

    pub fn new(control: pontia_agent_control::AgentControl) -> Self {
        Self::with_sampler(control.db(), Arc::new(HostLoadSampler))
    }

    pub fn with_sampler(db: SqlitePool, sampler: Arc<dyn LoadSampler>) -> Self {
        Self {
            db,
            changes: tokio::sync::broadcast::channel(256).0,
            expected_target: None,
            runtime: Arc::default(),
            secrets: None,
            routes: None,
            edge_online: None,
            sources: Arc::new(SourceRegistry::new(vec![
                Arc::new(source::x_stream::Provider),
                Arc::new(source::linear::Linear),
                Arc::new(source::sentry::Sentry),
                Arc::new(source::shopify::Shopify),
                Arc::new(source::paddle::Paddle),
                Arc::new(source::webhook::Webhook),
                Arc::new(source::stripe::Stripe),
                Arc::new(source::github::GithubProvider),
                Arc::new(crate::source::PathWatchProvider),
                Arc::new(crate::source::RssProvider),
                Arc::new(SystemLoadProvider(sampler)),
            ])),
        }
    }

    pub fn with_secrets(mut self, secrets: Arc<dyn TriggerSecretStore>) -> Self {
        self.secrets = Some(secrets);
        self
    }
    pub fn with_webhooks(
        mut self,
        routes: Arc<dyn WebhookRoutes>,
        edge: tokio::sync::watch::Receiver<bool>,
    ) -> Self {
        self.routes = Some(routes);
        self.edge_online = Some(edge);
        self
    }

    /// Bind an authorized request to the target it inspected before reading the request body.
    pub fn at_target(mut self, row: &TriggerRow) -> Self {
        self.expected_target = Some((row.trigger_id.clone(), row.target_version));
        self
    }

    pub(crate) fn check_target(&self, row: &TriggerRow) -> Result<()> {
        if let Some((id, version)) = &self.expected_target
            && (id != &row.trigger_id || *version != row.target_version)
        {
            return Err(Error::NotFound(row.trigger_id.clone()));
        }
        Ok(())
    }

    pub async fn create(&self, r: CreateTrigger) -> Result<String> {
        self.create_source("system_load", r).await
    }

    pub async fn create_source(&self, kind: &str, r: CreateTrigger) -> Result<String> {
        let source = self.sources.get(kind)?;
        let poll = source.schedule().interval(r.poll_interval_sec)?;
        let cooldown = r
            .cooldown_sec
            .unwrap_or_else(|| source.default_cooldown_sec());
        validate(&r.name, &r.action_config, cooldown)?;
        let cfg = source
            .normalize_config(
                &r.source_config,
                &ConfigContext {
                    secrets: self.secrets.as_deref(),
                },
            )
            .await?;
        let disabled = if kind == "stripe" && !r.disabled {
            source::webhook::require_secret(kind, &cfg)?;
            false
        } else {
            r.disabled || source::webhook::missing_secret(kind, &cfg)
        };
        let insert = async |route| {
            let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
            require_target(&mut tx, &r.target).await?;
            source::github::require_app(&mut tx, kind, &cfg).await?;
            let id = format!("trg_{}", Uuid::now_v7());
            let (kind, app, target) = columns(&r.target);
            sqlx::query(
                "INSERT INTO triggers (trigger_id, name, source_kind, source_config,
                 action_config, target_kind, target_application_id, target_id,
                 enabled, disabled_reason, poll_interval_sec, cooldown_sec, next_check_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(r.name)
            .bind(source.kind())
            .bind(Json(cfg))
            .bind(Json(r.action_config))
            .bind(kind)
            .bind(app)
            .bind(target)
            .bind(!disabled)
            .bind(disabled.then_some("manual"))
            .bind(poll)
            .bind(cooldown)
            .bind(next_check(!disabled, poll))
            .execute(&mut *tx)
            .await?;
            if let Some((hook, route)) = route {
                source::webhook::WebhookRoute::insert(&mut tx, &id, hook, route).await?;
            }
            tx.commit().await?;
            self.runtime.notify_change();
            Ok(id)
        };
        if matches!(
            kind,
            "webhook" | "paddle" | "stripe" | "linear" | "shopify" | "sentry"
        ) {
            require_target(&mut *self.db.acquire().await?, &r.target).await?;
            let hook = Uuid::now_v7();
            self.with_new_route(hook, async |url| insert(Some((hook, url))).await)
                .await
        } else {
            insert(None).await
        }
    }

    pub async fn get(&self, id: &str) -> Result<TriggerRow> {
        let row = get(&mut *self.db.acquire().await?, id).await?;
        self.check_target(&row)?;
        Ok(row)
    }

    pub async fn describe(&self, id: &str) -> Result<TriggerView> {
        let mut row = self.get(id).await?;
        self.runtime.overlay(&mut row);
        let load = (row.source_kind == "system_load")
            .then(|| serde_json::from_value(row.source_state.0.clone()))
            .transpose()?;
        Ok(TriggerView {
            load,
            row,
            latest_event: self.events(id, 1, None).await?.pop(),
        })
    }

    pub async fn list(&self) -> Result<Vec<TriggerView>> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT trigger_id FROM triggers ORDER BY created_at DESC, trigger_id DESC",
        )
        .fetch_all(&self.db)
        .await?;
        let mut views = Vec::new();
        for id in ids {
            views.push(self.describe(&id).await?)
        }
        Ok(views)
    }

    pub async fn transfer(&self, id: &str, r: TransferTrigger) -> Result<()> {
        self.update(
            id,
            UpdateTrigger {
                transfer: Some(r),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn update(&self, id: &str, patch: UpdateTrigger) -> Result<()> {
        self.update_rule(id, patch, None).await
    }

    pub async fn update_rule(
        &self,
        id: &str,
        mut patch: UpdateTrigger,
        enabled: Option<bool>,
    ) -> Result<()> {
        if let Some(raw) = &patch.source_config {
            let row = self.get(id).await?;
            patch.source_config = Some(
                self.sources
                    .get(&row.source_kind)?
                    .normalize_config(
                        raw,
                        &ConfigContext {
                            secrets: self.secrets.as_deref(),
                        },
                    )
                    .await?,
            )
        }
        let _guard = self.runtime.lock(id).lock_owned().await;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let row = get(&mut tx, id).await?;
        self.check_target(&row)?;
        let reset = patch.transfer.is_some() || patch.source_config.is_some();
        let name = patch.name.unwrap_or_else(|| row.name.clone());
        let action = patch
            .action_config
            .unwrap_or_else(|| row.action_config.0.clone());
        let poll = self
            .sources
            .get(&row.source_kind)?
            .schedule()
            .interval(patch.poll_interval_sec.or(row.poll_interval_sec))?;
        let cooldown = patch.cooldown_sec.unwrap_or(row.cooldown_sec);
        validate(&name, &action, cooldown)?;
        let version = row.target_version + i64::from(patch.transfer.is_some());
        let (target, enabled, reason) = if let Some(t) = patch.transfer {
            require_target(&mut tx, &t.target).await?;
            (t.target, t.enable, (!t.enable).then_some("manual"))
        } else if let Some(enable) = enabled.filter(|e| *e != row.enabled) {
            let target = row.delivery_target();
            if enable {
                require_target(&mut tx, &target).await?
            }
            (target, enable, (!enable).then_some("manual"))
        } else {
            (
                row.delivery_target(),
                row.enabled,
                row.disabled_reason.as_deref(),
            )
        };
        if enabled {
            source::webhook::require_secret(
                &row.source_kind,
                patch.source_config.as_ref().unwrap_or(&row.source_config.0),
            )?;
        }
        if enabled || patch.source_config.is_some() {
            source::github::require_app(
                &mut tx,
                &row.source_kind,
                patch.source_config.as_ref().unwrap_or(&row.source_config.0),
            )
            .await?;
        }
        let (kind, app, target_id) = columns(&target);
        sqlx::query(
            "UPDATE triggers SET name=?1, source_config=?2, action_config=?3,
             poll_interval_sec=?4, cooldown_sec=?5,
             target_kind=?6, target_application_id=?7, target_id=?8, target_version=?9,
             enabled=?10, disabled_reason=?11,
             source_state=CASE WHEN ?12 OR enabled<>?10 THEN '{}' ELSE source_state END,
             cooldown_until=CASE WHEN ?12 THEN NULL ELSE cooldown_until END,
             last_checked_at=CASE WHEN ?12 THEN NULL ELSE last_checked_at END,
             last_error=CASE WHEN ?12 THEN NULL ELSE last_error END,
             consecutive_errors=CASE WHEN ?12 THEN 0 ELSE consecutive_errors END,
             next_check_at=?13, updated_at=?14 WHERE trigger_id=?15",
        )
        .bind(name)
        .bind(Json(patch.source_config.unwrap_or(row.source_config.0)))
        .bind(Json(action))
        .bind(poll)
        .bind(cooldown)
        .bind(kind)
        .bind(app)
        .bind(target_id)
        .bind(version)
        .bind(enabled)
        .bind(reason)
        .bind(reset)
        .bind(next_check(enabled, poll))
        .bind(stamp(Timestamp::now()))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.runtime.invalidate(id);
        Ok(())
    }

    pub async fn enable(&self, id: &str) -> Result<()> {
        self.set_enabled(id, true).await
    }

    pub async fn disable(&self, id: &str) -> Result<()> {
        self.set_enabled(id, false).await
    }

    async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let row = get(&mut tx, id).await?;
        self.check_target(&row)?;
        if enabled {
            source::webhook::require_secret(&row.source_kind, &row.source_config)?;
            source::github::require_app(&mut tx, &row.source_kind, &row.source_config).await?;
            require_target(&mut tx, &row.delivery_target()).await?
        }
        if enabled != row.enabled {
            sqlx::query(
                "UPDATE triggers SET enabled=?, disabled_reason=?, source_state='{}',
                 next_check_at=?, updated_at=? WHERE trigger_id=?",
            )
            .bind(enabled)
            .bind((!enabled).then_some("manual"))
            .bind(next_check(enabled, row.poll_interval_sec))
            .bind(stamp(Timestamp::now()))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.runtime.invalidate(id);
        Ok(())
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let version = match &self.expected_target {
            Some((expected, version)) if expected == id => Some(*version),
            Some(_) => return Err(Error::NotFound(id.into())),
            None => None,
        };
        let hook: Option<String> =
            sqlx::query_scalar("SELECT hook_id FROM webhook_hooks WHERE trigger_id=?")
                .bind(id)
                .fetch_optional(&self.db)
                .await?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let targets = sqlx::query_as::<_, (String, String)>(
            "SELECT DISTINCT target_application_id, target_id FROM trigger_events
             WHERE trigger_id=? AND target_kind='application' AND event_kind!='suppressed'",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        if sqlx::query(
            "DELETE FROM triggers WHERE trigger_id=?1 AND (?2 IS NULL OR target_version=?2)",
        )
        .bind(id)
        .bind(version)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 0
        {
            return Err(Error::NotFound(id.into()));
        }
        tx.commit().await?;
        for (application_id, target_id) in targets {
            let _ = self.changes.send(DeliveryTarget::Application {
                application_id,
                target_id,
            });
        }
        self.runtime.invalidate(id);
        if let Some(hook) = hook {
            self.remove_route(&hook).await;
        }
        Ok(())
    }

    pub async fn dry_run(&self, id: &str) -> Result<Preview> {
        self.dry_run_sample(id, None).await
    }
    pub async fn dry_run_sample(&self, id: &str, sample: Option<Value>) -> Result<Preview> {
        let row = self.get(id).await?;
        let preview = self
            .sources
            .get(&row.source_kind)?
            .dry_run(source::DryRunContext {
                row: &row,
                now: Timestamp::now(),
                evaluation: sample,
            })
            .await?;
        let invalid_reason =
            inspect_target_invalidation(&mut *self.db.acquire().await?, &row.delivery_target())
                .await?;
        Ok(Preview {
            message: self.format_message(&row, "fired", &preview.raw_body, &preview.evaluation),
            evaluation: preview.evaluation,
            invalid_reason,
        })
    }
}
