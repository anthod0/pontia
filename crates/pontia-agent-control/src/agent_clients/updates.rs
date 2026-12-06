use super::*;
use pontia_storage_sqlite::repositories::agent_clients::LatestVersion;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheck {
    pub status: String,
    pub update_available: bool,
    pub latest_version: Option<String>,
    pub checked_at: Option<String>,
    pub stale: bool,
    pub error: Option<String>,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Upgrade {
    pub supported: bool,
    pub unavailable_reason: Option<String>,
    pub active_session_count: Option<i64>,
}

fn status(local: Option<&str>, latest: Option<&str>) -> &'static str {
    let parse = |s: &str| semver::Version::parse(s).ok();
    match (local.and_then(parse), latest.and_then(parse)) {
        (Some(local), Some(latest)) if latest.cmp_precedence(&local).is_gt() => "update_available",
        (Some(_), Some(_)) => "up_to_date",
        _ => "unknown",
    }
}

impl AgentClientService {
    pub async fn refresh(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
    ) -> Result<()> {
        self.probe_version(client, key, context, true).await?;
        self.repository.clear_model_catalog(client, key).await?;
        if let Some(changes) = &self.changes {
            changes.client_configuration_changed(client);
        }
        Ok(())
    }

    pub(super) async fn update_metadata(
        &self,
        client: &str,
        key: &str,
        url: Option<&str>,
        reason: &str,
        local: Option<&str>,
    ) -> Result<UpdateCheck> {
        let row = self.repository.latest_version(client, key).await?;
        let row = if row.release_url.as_deref() == url {
            row
        } else {
            LatestVersion::default()
        };
        let status = if url.is_none() {
            "unsupported"
        } else {
            status(local, row.latest_version.as_deref())
        };
        Ok(UpdateCheck {
            status: status.into(),
            update_available: status == "update_available",
            stale: row.latest_version.is_some() && (row.expired || row.check_error.is_some()),
            latest_version: row.latest_version,
            checked_at: row.latest_checked_at,
            error: row.check_error,
            unavailable_reason: url.is_none().then(|| reason.into()),
        })
    }

    pub async fn check_update(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
        manual: bool,
    ) -> Result<()> {
        let config = self
            .configuration(client)
            .map_err(|_| Error::NotFound(format!("Client not found: {client}")))?;
        if !config.keys().iter().any(|k| k == key) {
            return Err(Error::NotFound("Client entry not found".into()));
        }
        let Some(installer) = self.clients.installer(client, key) else {
            return Ok(());
        };
        let Some(url) = installer.latest_url(context) else {
            return Ok(());
        };
        let mut row = self.repository.latest_version(client, key).await?;
        if !self
            .repository
            .claim_latest_check(client, key, &url, manual)
            .await?
        {
            return Ok(());
        }
        if row.release_url.as_ref() != Some(&url) {
            row = LatestVersion::default();
        }
        let etag = row.latest_version.as_ref().and(row.etag.as_deref());
        match installer.latest(&url, etag).await {
            Ok(result) => {
                if let Some((version, etag)) = result {
                    row.latest_version = Some(version);
                    row.etag = etag;
                }
                row.check_error = None;
                row.retry_delay = None;
            }
            Err(error) => {
                row.check_error = Some(error.to_string());
                row.retry_delay = Some((row.retry_delay.unwrap_or(30) * 2).clamp(60, 21600));
            }
        }
        let (local, _) = self.repository.local_version(client, key).await?;
        self.repository
            .finish_latest_check(
                client,
                key,
                &url,
                &row,
                status(local.as_deref(), row.latest_version.as_deref()),
            )
            .await
    }
}
