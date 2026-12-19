use super::*;
use reqwest::{Response, StatusCode, header::WWW_AUTHENTICATE};
use serde::de::DeserializeOwned;

pub(super) fn endpoint(raw: &str) -> Result<Url> {
    let invalid = || error("Invalid or insecure OAuth endpoint");
    let url = Url::parse(raw).map_err(|_| invalid())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https"
            || url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) const CIMD_ID: &str = "https://app.pontia.dev/client-metadata.json";
const PUBLIC_REDIRECT: &str = "https://app.pontia.dev/settings/mcp/oauth/callback";

pub(super) fn redirect(raw: &str) -> Result<()> {
    let configured =
        std::env::var("PONTIA_MCP_OAUTH_REDIRECT_URI").unwrap_or_else(|_| PUBLIC_REDIRECT.into());
    let url = endpoint(raw)?;
    if (url.scheme() == "https" && configured == raw)
        || (url.scheme() == "http"
            && matches!(url.port_or_known_default(), Some(1..))
            && raw
                == format!(
                    "http://{}:{}/dashboard/settings/mcp/oauth/callback",
                    url.host_str().unwrap_or_default(),
                    url.port_or_known_default().unwrap_or_default()
                ))
    {
        Ok(())
    } else {
        Err(error("Invalid OAuth redirect URI"))
    }
}

pub(super) async fn body<T: DeserializeOwned>(mut response: Response) -> Result<T> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| network())? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(error("OAuth response too large"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| error("Invalid OAuth response"))
}

#[derive(Deserialize)]
struct Resource {
    resource: String,
    authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

impl Resource {
    fn matches(&self, target: &Url) -> Result<bool> {
        let resource = endpoint(&self.resource)?;
        let path = resource.path();
        Ok(resource.query().is_none()
            && resource.origin() == target.origin()
            && target.path().strip_prefix(path).is_some_and(|rest| {
                rest.is_empty() || path.ends_with('/') || rest.starts_with('/')
            }))
    }
}

#[derive(Deserialize)]
struct Metadata {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: Option<String>,
    #[serde(default)]
    client_id_metadata_document_supported: bool,
    revocation_endpoint: Option<String>,
    code_challenge_methods_supported: Vec<String>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

fn challenge(header: &str, key: &str) -> Option<String> {
    let (scheme, fields) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    fields.split(',').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case(key)
            .then(|| v.trim().trim_matches('"').to_owned())
    })
}

fn well_known(url: &Url, kind: &str) -> Vec<String> {
    let root = format!("{}/.well-known/{kind}", url.origin().ascii_serialization());
    let path = url.path().trim_end_matches('/');
    if path.is_empty() {
        return vec![root];
    }
    let mut urls = vec![format!("{root}{path}")];
    if kind == "oauth-protected-resource" {
        urls.push(root)
    }
    if kind == "openid-configuration" {
        urls.push(format!(
            "{}{path}/.well-known/{kind}",
            url.origin().ascii_serialization()
        ))
    }
    urls
}

impl Engine {
    async fn discover_document<T: DeserializeOwned>(&self, urls: Vec<String>) -> Result<Option<T>> {
        for url in urls {
            let response = self
                .http
                .get(endpoint(&url)?)
                .send()
                .await
                .map_err(|_| network())?;
            match response.status() {
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => continue,
                StatusCode::OK => return body(response).await.map(Some),
                _ => return Err(error("OAuth discovery failed")),
            }
        }
        Ok(None)
    }

    pub(super) async fn discover(
        &self,
        r: &mut Record,
        url: &str,
        preset: Option<&str>,
        redirect: &str,
        c: &mut SecretChanges,
    ) -> Result<(String, bool)> {
        let target = endpoint(url)?;
        let probe = self
            .http
            .get(target.clone())
            .send()
            .await
            .map_err(|_| network())?;
        let param = |key| {
            if probe.status() == StatusCode::UNAUTHORIZED {
                probe
                    .headers()
                    .get_all(WWW_AUTHENTICATE)
                    .iter()
                    .filter_map(|h| h.to_str().ok())
                    .find_map(|h| challenge(h, key))
            } else {
                None
            }
        };
        let mut scope = param("scope");
        let mut urls = well_known(&target, "oauth-protected-resource");
        if let Some(hint) = param("resource_metadata") {
            urls.insert(0, hint)
        }
        drop(probe);
        let (resource, issuer) = if let Some(prm) = self.discover_document::<Resource>(urls).await?
        {
            if !prm.matches(&target)? {
                return Err(error("MCP resource mismatch"));
            }
            if scope.is_none() {
                scope = Some(prm.scopes_supported.join(" "))
            }
            (
                prm.resource,
                prm.authorization_servers
                    .into_iter()
                    .next()
                    .ok_or_else(|| error("Missing OAuth issuer"))?,
            )
        } else {
            // Older MCP servers host the authorization server at the resource origin.
            (url.to_owned(), target.origin().ascii_serialization())
        };
        let issuer_url = endpoint(&issuer)?;
        if issuer_url.query().is_some() {
            return Err(error("Invalid OAuth issuer"));
        }
        let mut urls = well_known(&issuer_url, "oauth-authorization-server");
        urls.extend(well_known(&issuer_url, "openid-configuration"));
        let meta = self
            .discover_document::<Metadata>(urls)
            .await?
            .ok_or_else(|| error("Missing OAuth metadata"))?;
        if meta.issuer != issuer
            || !meta
                .code_challenge_methods_supported
                .iter()
                .any(|m| m == "S256")
        {
            return Err(error("OAuth issuer mismatch or missing PKCE S256"));
        }
        for raw in [
            Some(&meta.authorization_endpoint),
            Some(&meta.token_endpoint),
            meta.registration_endpoint.as_ref(),
            meta.revocation_endpoint.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            endpoint(raw)?;
        }
        let changed = r
            .authorization_server
            .as_ref()
            .is_some_and(|v| v != &issuer);
        if changed && r.manual_client_secret_id.is_some() {
            return Err(error("OAuth issuer changed. Reconfigure the manual client"));
        }
        let prefer_dcr = preset == Some("airtable");
        let cimd = r.manual_client_id.is_none()
            && !prefer_dcr
            && meta.client_id_metadata_document_supported
            && (redirect == PUBLIC_REDIRECT
                || (redirect.starts_with("http://")
                    && redirect.ends_with("/dashboard/settings/mcp/oauth/callback")))
            && meta
                .token_endpoint_auth_methods_supported
                .as_ref()
                .is_none_or(|methods| methods.iter().any(|m| m == "none"));
        let client_changed = changed
            || (r.dcr_client_id.is_some() && cimd != r.is_cimd())
            || r.dcr_redirect_uri.as_deref().is_some_and(|v| v != redirect)
            || r.dcr_client_secret_expires_at
                .is_some_and(|t| t > 0 && t <= now());
        if client_changed {
            r.clear_client(c)?;
        }
        let token_endpoint_changed = r.token_endpoint.as_ref() != Some(&meta.token_endpoint);
        r.resource = Some(resource);
        r.authorization_server = Some(issuer);
        r.authorization_endpoint = Some(meta.authorization_endpoint);
        r.token_endpoint = Some(meta.token_endpoint);
        r.registration_endpoint = meta.registration_endpoint;
        r.revocation_endpoint = meta.revocation_endpoint;
        let scope = if r.scopes.is_empty() {
            scope.unwrap_or_default()
        } else {
            r.scopes.join(" ")
        };
        if r.manual_client_id.is_some() {
            r.token_endpoint_auth_method = Some(
                if r.manual_client_secret_id.is_none() {
                    "none"
                } else if let Some(methods) = meta.token_endpoint_auth_methods_supported {
                    if methods.iter().any(|m| m == "client_secret_basic") {
                        "client_secret_basic"
                    } else if methods.iter().any(|m| m == "client_secret_post") {
                        "client_secret_post"
                    } else {
                        return Err(error("Unsupported OAuth client authentication"));
                    }
                } else {
                    "client_secret_basic"
                }
                .into(),
            );
        } else if cimd {
            // Persist the automatic client in the same slot used for DCR so refresh
            // and revocation keep the original identity across restarts.
            r.dcr_client_id = Some(CIMD_ID.into());
            r.dcr_redirect_uri = Some(redirect.into());
            r.token_endpoint_auth_method = Some("none".into());
        } else if r.dcr_client_id.is_none() {
            self.register(r, redirect, &scope, c).await?;
        }
        Ok((scope, client_changed || token_endpoint_changed))
    }

    async fn register(
        &self,
        r: &mut Record,
        redirect: &str,
        scope: &str,
        c: &mut SecretChanges,
    ) -> Result<()> {
        #[derive(Deserialize)]
        struct Registration {
            client_id: String,
            client_secret: Option<String>,
            client_secret_expires_at: Option<i64>,
            token_endpoint_auth_method: Option<String>,
        }
        let uri = r
            .registration_endpoint
            .as_ref()
            .ok_or_else(|| error("Manual OAuth client ID required"))?;
        let mut payload = serde_json::json!({
            "client_name":"Pontia",
            "redirect_uris":[redirect],
            "application_type": if redirect.starts_with("http://") { "native" } else { "web" },
            "grant_types":["authorization_code","refresh_token"],
            "response_types":["code"],
            "token_endpoint_auth_method":"none"
        });
        if !scope.is_empty() {
            payload["scope"] = scope.into();
        }
        let response = self
            .http
            .post(uri)
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .map_err(|_| network())?;
        if !response.status().is_success() {
            return Err(error("OAuth client registration failed"));
        }
        let reg: Registration = body(response).await?;
        let method =
            reg.token_endpoint_auth_method
                .as_deref()
                .unwrap_or(if reg.client_secret.is_some() {
                    "client_secret_basic"
                } else {
                    "none"
                });
        if reg.client_id.is_empty()
            || !matches!(
                method,
                "none" | "client_secret_basic" | "client_secret_post"
            )
            || method != "none" && reg.client_secret.as_deref().is_none_or(str::is_empty)
        {
            return Err(error("Invalid OAuth client registration"));
        }
        r.token_endpoint_auth_method = Some(method.into());
        r.dcr_client_id = Some(reg.client_id);
        r.dcr_redirect_uri = Some(redirect.into());
        r.dcr_client_secret_expires_at = reg.client_secret_expires_at;
        c.replace(&mut r.dcr_client_secret_id, reg.client_secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(resource: &str, target: &str) -> Result<bool> {
        Resource {
            resource: resource.into(),
            authorization_servers: vec![],
            scopes_supported: vec![],
        }
        .matches(&endpoint(target)?)
    }

    #[test]
    fn resource_matches_same_origin_paths_at_segment_boundaries() {
        for (resource, target) in [
            ("/mcp", "/mcp"),
            ("/", "/mcp"),
            ("/", "/v1/mcp"),
            ("/api", "/api/mcp"),
            ("/api/", "/api/mcp"),
        ] {
            assert!(
                matches(
                    &format!("https://example.com{resource}"),
                    &format!("https://example.com:443{target}")
                )
                .unwrap(),
                "{resource} should match {target}"
            );
        }
    }

    #[test]
    fn resource_rejects_partial_segments_deeper_paths_and_other_origins() {
        let target = "https://localhost/api2/mcp";
        for resource in [
            "https://localhost/api",
            "https://localhost/api2/mcp/v2",
            "https://example.com/",
            "https://localhost:8443/",
            "http://localhost:443/",
            "https://localhost/?tenant=1",
        ] {
            assert!(!matches(resource, target).unwrap(), "{resource}");
        }
        assert!(matches("https://localhost/#fragment", target).is_err());
    }
}
