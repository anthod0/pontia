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
    async fn oauth_secret(&self, key: &str) -> Result<String> {
        let dir = self.dir.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || vault::secret(&dir, &key))
            .await
            .map_err(std::io::Error::other)?
    }

    async fn post(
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
                secret = self.oauth_secret(id).await?;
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
        let provider = device::provider(r);
        if provider.is_none_or(|p| p.send_resource) {
            fields.push(("resource", r.resource()?));
        }
        let response = self
            .post(r, r.token_endpoint.as_deref().unwrap_or_default(), &fields)
            .await?
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| Failure::Transient)?;
        let success = response.status().is_success();
        if !success && !response.status().is_client_error() {
            return Err(Failure::Transient);
        }
        body::<Reply>(response).await?.validate(
            success,
            provider.is_some_and(|p| !success || p.accept_success_errors),
        )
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
        let token = self.oauth_secret(key).await?;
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
                    && let Ok(token) = self.oauth_secret(key).await
                    && let Ok(request) = self
                        .post(&r, uri, &[("token", &token), ("token_type_hint", hint)])
                        .await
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

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Error { error: String },
    Token(Token),
}
impl Reply {
    fn validate(self, success: bool, device_errors: bool) -> std::result::Result<Token, Failure> {
        let token = match self {
            Reply::Token(token) if success => token,
            Reply::Error { error } if device_errors => return Err(device::failure(&error)),
            Reply::Error { error } if !success => {
                for reason in ["invalid_grant", "invalid_client", "unauthorized_client"] {
                    if error == reason {
                        return Err(Failure::Rejected(reason));
                    }
                }
                return Err(Failure::Transient);
            }
            _ => return Err(Failure::Transient),
        };
        if !token.token_type.eq_ignore_ascii_case("bearer")
            || token.access_token.is_empty()
            || !token.access_token.bytes().all(|b| b.is_ascii_graphic())
            || token.refresh_token.as_deref() == Some("")
        {
            return Err(Failure::Transient);
        }
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn github_token_and_error_responses_use_http_success() {
        for (reason, expected) in [
            ("authorization_pending", "authorization_pending"),
            ("slow_down", "slow_down"),
            ("access_denied", "access_denied"),
            ("bad_refresh_token", "invalid_grant"),
            ("expired_token", "invalid_grant"),
        ] {
            let reply: Reply = serde_json::from_value(json!({"error":reason})).unwrap();
            assert!(
                matches!(reply.validate(true,true), Err(Failure::Rejected(actual)) if actual == expected)
            );
        }
        let reply: Reply = serde_json::from_value(json!({"access_token":"access","refresh_token":"refresh","token_type":"bearer","expires_in":28800,"scope":""})).unwrap();
        let Ok(token) = reply.validate(true, true) else {
            panic!("expected a token")
        };
        assert_eq!(token.refresh_token.as_deref(), Some("refresh"));
        assert_eq!(token.expires_in, Some(28800));
    }
}
