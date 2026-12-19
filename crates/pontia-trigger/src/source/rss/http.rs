use super::State;
use crate::{Error, Result};
use reqwest::{Client, StatusCode, header::*};
use std::{net::IpAddr, time::Duration};
use url::Url;

const LIMIT: usize = 2 * 1024 * 1024;

fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0 | 224.., ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18..=19, ..]
                )
        }
        // Only global unicast, excluding special assignments, documentation and 6to4.
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, 0..=0xfff, ..]
                )
        }
    }
}

pub(super) fn validate(url: &Url) -> Result<()> {
    let valid = match url.host() {
        Some(url::Host::Domain(host)) => {
            let name = host.trim_end_matches('.');
            !name.is_empty() && name != "localhost" && !name.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(v)) => public(v.into()),
        Some(url::Host::Ipv6(v)) => public(v.into()),
        None => false,
    };
    if valid
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(())
    } else {
        Err(Error::Domain("expected a public HTTP(S) feed URL".into()))
    }
}

async fn client(url: &Url) -> Result<Client> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Pontia feed reader");
    #[cfg(test)]
    if url.domain() == Some("feed.test") {
        let address = super::tests::SERVER.with(|addr| *addr);
        return builder
            .resolve("feed.test", address)
            .build()
            .map_err(failure);
    }
    if let Some(domain) = url.domain() {
        let addresses: Vec<_> =
            tokio::net::lookup_host((domain, url.port_or_known_default().unwrap()))
                .await
                .map_err(|_| Error::Unavailable("feed DNS lookup failed".into()))?
                .collect();
        if addresses.is_empty() || addresses.iter().any(|a| !public(a.ip())) {
            return Err(Error::Domain(
                "feed must resolve to public addresses".into(),
            ));
        }
        // Pin the validated answers while preserving the Host header and TLS name.
        builder = builder.resolve_to_addrs(domain, &addresses);
    }
    builder.build().map_err(failure)
}

fn failure(e: reqwest::Error) -> Error {
    Error::Unavailable(e.without_url().to_string())
}

pub(super) async fn fetch(url: Url, state: &State) -> Result<Option<(State, Vec<u8>)>> {
    tokio::time::timeout(Duration::from_secs(15), request(url, state))
        .await
        .map_err(|_| Error::Unavailable("feed request timed out".into()))?
}

async fn request(mut url: Url, state: &State) -> Result<Option<(State, Vec<u8>)>> {
    for _ in 0..=5 {
        validate(&url)?;
        let mut req = client(&url).await?.get(url.clone());
        let conditional = state.endpoint.as_deref() == Some(url.as_str());
        if conditional {
            if let Some(tag) = &state.etag {
                req = req.header(IF_NONE_MATCH, tag);
            }
            if let Some(date) = &state.modified {
                req = req.header(IF_MODIFIED_SINCE, date);
            }
        }
        let mut response = req.send().await.map_err(failure)?;
        let header = |key: HeaderName| {
            response
                .headers()
                .get(key)?
                .to_str()
                .ok()
                .map(str::to_owned)
        };
        match response.status() {
            StatusCode::NOT_MODIFIED if conditional => return Ok(None),
            StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT => {
                url = header(LOCATION)
                    .and_then(|loc| url.join(&loc).ok())
                    .ok_or_else(|| Error::Unavailable("invalid feed redirect".into()))?;
                continue;
            }
            StatusCode::OK => {}
            status => return Err(Error::Unavailable(format!("feed returned {status}"))),
        }
        let next = State {
            endpoint: Some(url.to_string()),
            etag: header(ETAG),
            modified: header(LAST_MODIFIED),
            ..Default::default()
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failure)? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err(Error::Unavailable("feed exceeds 2 MiB".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok(Some((next, bytes)));
    }
    Err(Error::Unavailable("too many feed redirects".into()))
}
