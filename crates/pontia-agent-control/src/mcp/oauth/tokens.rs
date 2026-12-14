use super::*;

#[derive(Deserialize)]
pub(super) struct Token {
    access_token: String,
    refresh_token: Option<String>,
    token_type: String,
    expires_in: Option<i64>,
    scope: Option<String>,
}

impl Record {
    pub(super) fn apply_token(&mut self, token: Token, c: &mut SecretChanges) -> Result<()> {
        c.replace(&mut self.access_token_secret_id, Some(token.access_token))?;
        if token.refresh_token.is_some() {
            c.replace(&mut self.refresh_token_secret_id, token.refresh_token)?;
        }
        self.token_type = Some("Bearer".into());
        if token.scope.is_some() {
            self.granted_scope = token.scope;
        }
        self.access_token_expires_at = token
            .expires_in
            .map(|seconds| now().saturating_add(seconds));
        self.last_refresh_error = None;
        Ok(())
    }
}

fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

pub(super) enum Failure {
    Transient,
    Rejected(&'static str),
}
impl From<Error> for Failure {
    fn from(_: Error) -> Self {
        Self::Transient
    }
}

impl McpService {
    fn post(
        &self,
        r: &Record,
        uri: &str,
        fields: &[(&str, &str)],
    ) -> Result<reqwest::RequestBuilder> {
        let mut fields = fields.to_vec();
        let request = self.oauth.http.post(endpoint(uri)?);
        let client = r.client()?;
        let secret;
        match r.token_endpoint_auth_method.as_deref() {
            Some("none") => {}
            Some(method @ ("client_secret_basic" | "client_secret_post")) => {
                let id = r
                    .manual_client_secret_id
                    .as_ref()
                    .or(r.dcr_client_secret_id.as_ref())
                    .ok_or_else(|| error("Missing OAuth client secret"))?;
                secret = vault::secret(&self.dir, id)?;
                if method == "client_secret_basic" {
                    return Ok(request
                        .basic_auth(encode(client), Some(encode(&secret)))
                        .form(&fields));
                }
                fields.push(("client_secret", &secret));
            }
            _ => return Err(error("Unsupported OAuth client authentication")),
        }
        fields.push(("client_id", client));
        Ok(request.form(&fields))
    }

    pub(super) async fn request_token(
        &self,
        r: &Record,
        fields: &[(&str, &str)],
    ) -> std::result::Result<Token, Failure> {
        let mut fields = fields.to_vec();
        fields.push(("resource", r.resource()?));
        let response = self
            .post(r, r.token_endpoint.as_deref().unwrap_or_default(), &fields)?
            .send()
            .await
            .map_err(|_| Failure::Transient)?;
        if !response.status().is_success() {
            if response.status().is_client_error() {
                #[derive(Deserialize)]
                struct Rejection {
                    error: String,
                }
                let rejection: Rejection = body(response).await?;
                for reason in ["invalid_grant", "invalid_client", "unauthorized_client"] {
                    if rejection.error == reason {
                        return Err(Failure::Rejected(reason));
                    }
                }
            }
            return Err(Failure::Transient);
        }
        let token: Token = body(response).await?;
        if !token.token_type.eq_ignore_ascii_case("bearer")
            || token.access_token.is_empty()
            || !token.access_token.bytes().all(|b| b.is_ascii_graphic())
            || token.refresh_token.as_deref() == Some("")
        {
            return Err(Failure::Transient);
        }
        Ok(token)
    }

    pub(in crate::mcp) async fn refresh(&self, id: &str, revision: &str) -> Result<()> {
        let _guard = tokio::time::timeout(Duration::from_secs(8), self.oauth.lock(id))
            .await
            .map_err(|_| network())?;
        let mut r = self.record(id).await?;
        // Another waiter may already have rotated the refresh token or recorded a failure.
        if r.updated_at != revision {
            return Ok(());
        }
        let Some(key) = &r.refresh_token_secret_id else {
            return Ok(());
        };
        let token = vault::secret(&self.dir, key)?;
        let mut c = SecretChanges::new(&self.dir);
        match self
            .request_token(
                &r,
                &[("grant_type", "refresh_token"), ("refresh_token", &token)],
            )
            .await
        {
            Ok(token) => r.apply_token(token, &mut c)?,
            Err(Failure::Rejected(reason)) => {
                if reason == "invalid_grant" {
                    r.clear_tokens(&mut c)?;
                } else {
                    r.clear_client(&mut c)?;
                    self.oauth.cancel(id);
                }
                r.last_refresh_error = Some(reason.into());
            }
            Err(Failure::Transient) => r.last_refresh_error = Some("OAuth refresh failed".into()),
        }
        self.persist(id, &r, c).await
    }

    pub async fn oauth_logout(&self, id: &str) -> Result<McpServer> {
        let _guard = self.oauth.lock(id).await;
        let mut r = self.record(id).await?;
        self.oauth.cancel(id);
        if let Some(uri) = &r.revocation_endpoint {
            for (key, hint) in [
                (&r.refresh_token_secret_id, "refresh_token"),
                (&r.access_token_secret_id, "access_token"),
            ] {
                if let Some(key) = key
                    && let Ok(token) = vault::secret(&self.dir, key)
                    && let Ok(request) =
                        self.post(&r, uri, &[("token", &token), ("token_type_hint", hint)])
                {
                    let _ = request.send().await;
                }
            }
        }
        let mut c = SecretChanges::new(&self.dir);
        r.clear_tokens(&mut c)?;
        self.persist(id, &r, c).await?;
        self.get(id).await
    }
}
