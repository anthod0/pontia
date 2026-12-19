mod http;
#[cfg(test)]
mod tests;

use super::{
    ConfigContext, DryRunContext, DryRunResult, EmittedEvent, PollContext, PollDecision,
    SourceProvider, SourceSchedule,
};
use crate::{sampler::Task, *};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use url::Url;

const WINDOW: usize = 1024;
const SHOW: usize = 5;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    url: String,
    keyword: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct State {
    endpoint: Option<String>,
    etag: Option<String>,
    modified: Option<String>,
    seen: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Batch {
    count: usize,
    entries: Vec<String>,
}

fn plain(text: &str) -> String {
    let rendered = html2text::config::plain_no_decorate()
        .string_from_read(text.as_bytes(), 4096)
        .unwrap_or_default();
    rendered.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn process(
    bytes: &[u8],
    mut next: State,
    previous: &State,
    keyword: Option<&str>,
    preview: bool,
) -> Result<(State, Batch)> {
    // Disable generated IDs so links and content have stable precedence.
    let mut feed = feed_rs::parser::Builder::new()
        .base_uri(next.endpoint.as_deref())
        .id_generator(|_, _, _| String::new())
        .build()
        .parse(bytes)
        .map_err(|_| Error::Unavailable("invalid RSS, Atom or JSON Feed".into()))?;
    // Preserve feed order for undated entries and ties.
    feed.entries.sort_by(|a, b| {
        b.published
            .as_ref()
            .or(b.updated.as_ref())
            .cmp(&a.published.as_ref().or(a.updated.as_ref()))
    });
    let known: HashSet<_> = previous.seen.iter().collect();
    let mut current = HashSet::new();
    let mut batch = Batch::default();
    let keyword = keyword.map(str::to_lowercase);
    for entry in feed.entries {
        let title = entry.title.as_ref().map_or("", |t| &t.content);
        let content = entry
            .content
            .as_ref()
            .and_then(|c| c.body.as_deref())
            .unwrap_or_default();
        let summary = entry.summary.as_ref().map_or(content, |s| &s.content);
        let link = entry
            .links
            .iter()
            .find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
            .map_or("", |l| l.href.as_str());
        let identity = if !entry.id.is_empty() {
            format!("id:{}", entry.id)
        } else if !link.is_empty() {
            format!("link:{link}")
        } else {
            format!("content:{title}\0{summary}\0{content}")
        };
        let key = hex::encode(Sha256::digest(identity));
        if !current.insert(key.clone()) {
            continue;
        }
        let fresh = preview || (previous.endpoint.is_some() && !known.contains(&key));
        next.seen.push(key);
        if fresh {
            let title = plain(title);
            let summary = plain(summary);
            if keyword.as_ref().is_none_or(|k| {
                title.to_lowercase().contains(k) || summary.to_lowercase().contains(k)
            }) {
                batch.count += 1;
                if batch.entries.len() < SHOW {
                    let label = if title.is_empty() { summary } else { title };
                    let label: String = label.chars().take(220).collect();
                    let link: String = link.chars().take(450).collect();
                    batch
                        .entries
                        .push(format!("- {label} {link}").trim_end().to_owned());
                }
            }
        }
        if next.seen.len() == WINDOW {
            break;
        }
    }
    next.seen.extend(
        previous
            .seen
            .iter()
            .filter(|k| !current.contains(*k))
            .take(WINDOW - next.seen.len())
            .cloned(),
    );
    Ok((next, batch))
}

fn url(raw: &str) -> Result<Url> {
    Url::parse(raw).map_err(|_| Error::Domain("invalid feed URL".into()))
}

async fn evaluate(row: &TriggerRow, preview: bool) -> Result<(State, Batch)> {
    let config: Config = serde_json::from_value(row.source_config.0.clone())?;
    let previous = if preview {
        State::default()
    } else {
        serde_json::from_value(row.source_state.0.clone())?
    };
    let Some((next, bytes)) = http::fetch(url(&config.url)?, &previous).await? else {
        return Ok((previous, Batch::default()));
    };
    tokio::task::spawn_blocking(move || {
        process(&bytes, next, &previous, config.keyword.as_deref(), preview)
    })
    .await
    .map_err(|_| Error::Unavailable("feed parsing failed".into()))?
}

fn event(row: &TriggerRow, kind: &'static str, batch: Batch) -> Result<EmittedEvent> {
    let summary = format!("Matching feed entries: {}", batch.count);
    let mut raw_body = format!("Trigger {kind}: {}\n{summary}\n", row.name);
    let metadata_len = raw_body.len();
    raw_body.push_str(&batch.entries.join("\n"));
    if batch.count > SHOW {
        raw_body.push_str(&format!("\nand {} more", batch.count - SHOW));
    }
    let mut payload = serde_json::to_value(&batch)?;
    payload["matched"] = (batch.count > 0).into();
    payload["metadata_len"] = metadata_len.into();
    payload["cooldown_until"] = row.cooldown_until.clone().into();
    Ok(EmittedEvent {
        kind,
        dedup_key: if kind == "suppressed" {
            row.cooldown_until
                .as_ref()
                .map(|t| format!("suppressed:{t}"))
        } else {
            None
        },
        summary,
        payload,
        raw_body,
        starts_cooldown: kind == "fired",
    })
}

pub struct RssProvider;
impl SourceProvider for RssProvider {
    fn kind(&self) -> &'static str {
        "rss"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Poll {
            default_interval_sec: 900,
            min_interval_sec: 300,
            max_interval_sec: 86400,
        }
    }
    fn default_cooldown_sec(&self) -> u32 {
        0
    }
    fn normalize_config<'a>(&'a self, raw: &'a Value, _: &'a ConfigContext<'a>) -> Task<'a, Value> {
        Box::pin(async move {
            let mut config: Config =
                serde_json::from_value(raw.clone()).map_err(|e| Error::Domain(e.to_string()))?;
            let parsed = url(&config.url)?;
            http::validate(&parsed)?;
            config.url = parsed.to_string();
            config.keyword = config
                .keyword
                .map(|k| k.trim().to_owned())
                .filter(|k| !k.is_empty());
            Ok(serde_json::to_value(config)?)
        })
    }
    fn evaluate_poll<'a>(&'a self, ctx: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async move {
            let (state, batch) = evaluate(ctx.row, false).await?;
            let event = if batch.count > 0 {
                let cooling = ctx
                    .row
                    .cooldown_until
                    .as_deref()
                    .map(parse)
                    .transpose()?
                    .is_some_and(|t| ctx.now < t);
                Some(event(
                    ctx.row,
                    if cooling { "suppressed" } else { "fired" },
                    batch,
                )?)
            } else {
                None
            };
            Ok(PollDecision {
                state: serde_json::to_value(state)?,
                event,
                can_defer_write: false,
            })
        })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let batch = evaluate(ctx.row, true).await?.1;
            let preview = event(ctx.row, "fired", batch)?;
            Ok(DryRunResult {
                evaluation: preview.payload,
                raw_body: preview.raw_body,
            })
        })
    }
    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent> {
        Box::pin(async move {
            let batch = match ctx.evaluation {
                Some(v) => serde_json::from_value(v)?,
                None => evaluate(ctx.row, true).await?.1,
            };
            event(ctx.row, "test", batch)
        })
    }
}
