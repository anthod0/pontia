use super::*;
use serde_json::json;
use std::{collections::BTreeMap, fs, io, path::Path, time::SystemTime};

const MAX_ENTRIES: usize = 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    path: String,
    filename: Option<String>,
    extension: Option<String>,
}

impl Config {
    fn sample(&self) -> io::Result<Snapshot> {
        let path = Path::new(&self.path);
        let mut snapshot = Snapshot::new();
        let root = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(snapshot),
            Err(e) => return Err(e),
        };
        snapshot.insert(".".into(), fingerprint(&root)?);
        if root.is_dir() {
            for (i, entry) in fs::read_dir(path)?.enumerate() {
                if i >= MAX_ENTRIES {
                    return Err(io::Error::other(format!(
                        "directory exceeds {MAX_ENTRIES} entries"
                    )));
                }
                let entry = entry?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| io::Error::other("invalid UTF-8 filename"))?;
                if self.filename.as_ref().is_some_and(|f| f != &name)
                    || self
                        .extension
                        .as_ref()
                        .is_some_and(|ext| Path::new(&name).extension() != Some(ext.as_ref()))
                {
                    continue;
                }
                match entry.metadata() {
                    Ok(meta) => {
                        snapshot.insert(name, fingerprint(&meta)?);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(snapshot)
    }
}

type Snapshot = BTreeMap<String, Value>;

fn fingerprint(meta: &fs::Metadata) -> io::Result<Value> {
    // Directory timestamps change for filtered or nested entries as well.
    if meta.is_dir() {
        return Ok(json!("directory"));
    }
    let kind = if meta.is_symlink() {
        "symlink"
    } else if meta.is_file() {
        "file"
    } else {
        "other"
    };
    let modified = meta
        .modified()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|e| format!("-{}", e.duration().as_nanos()));
    Ok(json!([kind, meta.len(), modified]))
}

#[derive(Serialize, Deserialize)]
struct Change {
    name: String,
    change: String,
}

#[derive(Serialize, Deserialize)]
struct Evaluation {
    path: String,
    exists: bool,
    changes: Vec<Change>,
}

async fn evaluate(row: &TriggerRow) -> Result<(Value, Evaluation)> {
    let config: Config = serde_json::from_value(row.source_config.0.clone())?;
    let path = config.path.clone();
    let current = tokio::task::spawn_blocking(move || config.sample())
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    let mut changes = vec![];
    if let Some(previous) = row.source_state["snapshot"].as_object() {
        for (name, value) in &current {
            let change = match previous.get(name) {
                None => "created",
                Some(old) if old != value => "modified",
                _ => continue,
            };
            changes.push(Change {
                name: name.clone(),
                change: change.into(),
            });
        }
        for name in previous.keys().filter(|k| !current.contains_key(*k)) {
            changes.push(Change {
                name: name.clone(),
                change: "removed".into(),
            });
        }
    }
    let evaluation = Evaluation {
        path,
        exists: current.contains_key("."),
        changes,
    };
    Ok((json!({"snapshot":current}), evaluation))
}

fn event(row: &TriggerRow, kind: &'static str, evaluation: Evaluation) -> EmittedEvent {
    let path = &evaluation.path;
    let changes = &evaluation.changes;
    let summary = match changes.first() {
        Some(first) if first.name == "." => format!("{path} · {}", first.change),
        Some(first) => format!(
            "{path} · {} {} ({} total)",
            first.change,
            first.name,
            changes.len()
        ),
        None => format!("{path} · no changes"),
    };
    let mut payload = json!(evaluation);
    payload["matched"] = json!(!changes.is_empty());
    let header = format!(
        "Trigger {kind}: {} ({})\nSource: path_watch\n",
        row.name, row.trigger_id
    );
    payload["cooldown_until"] = json!(row.cooldown_until);
    let raw_body = format!("{header}{payload}");
    payload["metadata_len"] = json!(header.len());
    EmittedEvent {
        kind,
        dedup_key: if kind == "suppressed" {
            row.cooldown_until
                .as_ref()
                .map(|t| format!("suppressed:{t}"))
        } else {
            None
        },
        raw_body,
        summary,
        payload,
        starts_cooldown: kind == "fired",
    }
}

pub struct PathWatchProvider;
impl SourceProvider for PathWatchProvider {
    fn kind(&self) -> &'static str {
        "path_watch"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Poll {
            default_interval_sec: 15,
            min_interval_sec: 5,
            max_interval_sec: 3600,
        }
    }
    fn default_cooldown_sec(&self) -> u32 {
        0
    }
    fn normalize_config<'a>(&'a self, raw: &'a Value, _: &'a ConfigContext<'a>) -> Task<'a, Value> {
        Box::pin(async move {
            let mut c: Config =
                serde_json::from_value(raw.clone()).map_err(|e| Error::Domain(e.to_string()))?;
            if !Path::new(&c.path).is_absolute() || c.path.contains('\0') {
                return Err(Error::Domain("expected an absolute watch path".into()));
            }
            c.filename = c.filename.filter(|f| !f.is_empty());
            c.extension = c
                .extension
                .filter(|e| !e.is_empty())
                .map(|e| e.trim_start_matches('.').to_owned());
            if c.filename
                .iter()
                .chain(&c.extension)
                .any(|s| s.contains(['/', '\0']))
                || c.extension
                    .as_ref()
                    .is_some_and(|s| s.is_empty() || s.contains('.'))
            {
                return Err(Error::Domain("invalid filename or extension".into()));
            }
            Ok(serde_json::to_value(c)?)
        })
    }
    fn evaluate_poll<'a>(&'a self, ctx: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async move {
            let (state, evaluation) = evaluate(ctx.row).await?;
            let event = if !evaluation.changes.is_empty() {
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
                    evaluation,
                ))
            } else {
                None
            };
            Ok(PollDecision {
                can_defer_write: state == ctx.row.source_state.0,
                state,
                event,
            })
        })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let (_, evaluation) = evaluate(ctx.row).await?;
            let preview = event(ctx.row, "fired", evaluation);
            Ok(DryRunResult {
                evaluation: preview.payload,
                raw_body: preview.raw_body,
            })
        })
    }
    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent> {
        Box::pin(async move {
            let evaluation = match ctx.evaluation {
                Some(value) => serde_json::from_value(value)?,
                None => evaluate(ctx.row).await?.1,
            };
            Ok(event(ctx.row, "test", evaluation))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_exact_names_and_rejects_incomplete_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            path: dir.path().display().to_string(),
            filename: Some("0".into()),
            extension: None,
        };
        for i in 0..MAX_ENTRIES {
            fs::File::create(dir.path().join(i.to_string())).unwrap();
        }
        let snapshot = config.sample().unwrap();
        assert_eq!(snapshot.len(), 2);
        assert!(snapshot.contains_key("0"));
        fs::File::create(dir.path().join("extra")).unwrap();
        assert!(config.sample().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn watches_the_link_itself() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path(), &link).unwrap();
        let config = Config {
            path: link.display().to_string(),
            filename: None,
            extension: None,
        };
        let before = config.sample().unwrap();
        fs::write(dir.path().join("nested"), "content").unwrap();
        assert_eq!(config.sample().unwrap(), before);
        assert_eq!(before["."][0], "symlink");
    }
}
