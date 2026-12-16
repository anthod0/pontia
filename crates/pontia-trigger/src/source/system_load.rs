use super::{
    ConfigContext, DryRunContext, DryRunResult, EmittedEvent, PollContext, PollDecision,
    SourceProvider, SourceSchedule, age,
};
use crate::{
    sampler::{LoadSampler, SystemLoadSample, Task},
    *,
};
use std::sync::Arc;

#[derive(Debug, Default, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Ok,
    Pending,
    Alerting,
}

#[derive(Debug, Default, Deserialize, Serialize, Clone, PartialEq)]
#[serde(default)]
pub struct LoadState {
    pub phase: Phase,
    pub breach_since: Option<String>,
    pub alerted_at: Option<String>,
    pub notified_in_cycle: bool,
    pub last_sample: Option<SystemLoadSample>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    Any,
    All,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SystemLoadConfig {
    pub cpu_percent: Option<f64>,
    pub memory_percent: Option<f64>,
    pub disk_percent: Option<f64>,
    #[serde(default = "root")]
    pub disk_path: String,
    #[serde(default)]
    pub match_mode: MatchMode,
    #[serde(default = "sustain")]
    pub sustain_sec: u32,
    #[serde(default)]
    pub notify_on_recovery: bool,
}

fn root() -> String {
    "/".into()
}

fn sustain() -> u32 {
    60
}

impl SystemLoadConfig {
    pub fn decode(raw: &Value) -> Result<Self> {
        let c: Self =
            serde_json::from_value(raw.clone()).map_err(|e| Error::Domain(e.to_string()))?;
        let thresholds = [c.cpu_percent, c.memory_percent, c.disk_percent];
        if thresholds.iter().all(Option::is_none)
            || thresholds
                .into_iter()
                .flatten()
                .any(|x| !(x > 0. && x <= 100.))
            || c.sustain_sec > 3600
            || c.disk_percent.is_some() && !std::path::Path::new(&c.disk_path).is_absolute()
        {
            return Err(Error::Domain(
                "invalid system load thresholds, sustain time or disk path".into(),
            ));
        }
        Ok(c)
    }

    fn metrics<'a>(
        &self,
        s: &'a SystemLoadSample,
    ) -> impl Iterator<Item = (&'static str, f64, f64)> + use<'a> {
        [
            ("CPU", Some(s.cpu_percent), self.cpu_percent),
            ("Memory", Some(s.memory_percent), self.memory_percent),
            (
                "Disk",
                s.disk.as_ref().map(|d| d.used_percent),
                self.disk_percent,
            ),
        ]
        .into_iter()
        .filter_map(|(name, x, t)| Some((name, x?, t?)))
    }

    fn evaluate(&self, sample: SystemLoadSample) -> Result<DryRunEvaluation> {
        if self.disk_percent.is_some() && sample.disk.is_none() {
            return Err(Error::Unavailable("missing disk sample".into()));
        }
        let mut breached = vec![];
        let mut recovered = true;
        let mut total = 0;
        for (name, x, t) in self.metrics(&sample) {
            total += 1;
            if x >= t {
                breached.push(format!("{name}: {x:.1}% (threshold >= {t:.1}%)"))
            }
            recovered &= if t <= 5. { x < t } else { x <= t - 5. };
        }
        let matched = match self.match_mode {
            MatchMode::Any => !breached.is_empty(),
            MatchMode::All => breached.len() == total,
        };
        Ok(DryRunEvaluation {
            sample,
            matched,
            recovered,
            breached,
        })
    }
}

#[derive(Serialize, Deserialize)]
pub struct DryRunEvaluation {
    pub sample: SystemLoadSample,
    pub matched: bool,
    pub recovered: bool,
    pub breached: Vec<String>,
}

struct Transition {
    kind: &'static str,
    key: String,
    sustained: i64,
}

fn event(
    row: &TriggerRow,
    kind: &'static str,
    key: Option<String>,
    eval: &DryRunEvaluation,
    sustained: i64,
) -> EmittedEvent {
    let summary = if kind == "suppressed" {
        format!(
            "Cooldown active until {}",
            row.cooldown_until.as_deref().unwrap()
        )
    } else if eval.breached.is_empty() {
        format!("{}: {kind}", row.name)
    } else {
        eval.breached.join(", ")
    };
    let payload = serde_json::json!({"sample":eval.sample,"cooldown_until":row.cooldown_until,"breached":eval.breached});

    EmittedEvent {
        kind,
        dedup_key: key,
        summary,
        payload,
        raw_body: crate::format::system_load_body(row, kind, eval, sustained),
        starts_cooldown: kind == "fired",
    }
}

pub struct SystemLoadProvider(pub Arc<dyn LoadSampler>);
impl SystemLoadProvider {
    async fn preview(&self, ctx: DryRunContext<'_>) -> Result<DryRunEvaluation> {
        match ctx.evaluation {
            Some(eval) => Ok(serde_json::from_value(eval)?),
            None => {
                self.sample(&SystemLoadConfig::decode(&ctx.row.source_config)?)
                    .await
            }
        }
    }

    async fn sample(&self, c: &SystemLoadConfig) -> Result<DryRunEvaluation> {
        c.evaluate(
            self.0
                .sample(c.disk_percent.map(|_| c.disk_path.as_str()))
                .await?,
        )
    }
}

impl SourceProvider for SystemLoadProvider {
    fn kind(&self) -> &'static str {
        "system_load"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Poll {
            default_interval_sec: 15,
            min_interval_sec: 5,
            max_interval_sec: 3600,
        }
    }
    fn default_cooldown_sec(&self) -> u32 {
        300
    }

    fn normalize_config<'a>(&'a self, raw: &'a Value, _: &'a ConfigContext<'a>) -> Task<'a, Value> {
        Box::pin(async move {
            let c = SystemLoadConfig::decode(raw)?;
            if c.disk_percent.is_some() {
                sampler::read_disk(&c.disk_path)
                    .await
                    .map_err(|e| Error::Domain(e.to_string()))?;
            }
            Ok(serde_json::to_value(c)?)
        })
    }

    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let row = ctx.row;
            let eval = self.preview(ctx).await?;
            Ok(DryRunResult {
                raw_body: crate::format::system_load_body(row, "fired", &eval, 0),
                evaluation: serde_json::to_value(eval)?,
            })
        })
    }

    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent> {
        Box::pin(async move {
            let row = ctx.row;
            let eval = self.preview(ctx).await?;
            Ok(event(row, "test", None, &eval, 0))
        })
    }

    fn evaluate_poll<'a>(&'a self, ctx: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async move {
            let row = ctx.row;
            let c = SystemLoadConfig::decode(&row.source_config)?;
            let evaluation = self.sample(&c).await?;
            let mut state: LoadState = serde_json::from_value(row.source_state.0.clone())?;
            let was_ok = state.phase == Phase::Ok;
            let stale = age(ctx.now, row.last_checked_at.as_deref())?
                > i64::from((ctx.interval_sec * 3).max(120)) * 1000;
            if stale && state.phase == Phase::Pending {
                state = LoadState::default()
            }
            let change = transition(
                &mut state,
                &c,
                &evaluation,
                ctx.now,
                row.cooldown_until.as_deref(),
            )?;
            state.last_sample = Some(evaluation.sample.clone());
            Ok(PollDecision {
                can_defer_write: was_ok && state.phase == Phase::Ok,
                state: serde_json::to_value(state)?,
                event: change.map(|t| event(row, t.kind, Some(t.key), &evaluation, t.sustained)),
            })
        })
    }
}

fn transition(
    state: &mut LoadState,
    c: &SystemLoadConfig,
    e: &DryRunEvaluation,
    now: Timestamp,
    cooldown: Option<&str>,
) -> Result<Option<Transition>> {
    if state.phase == Phase::Alerting {
        if !e.recovered {
            return Ok(None);
        }
        let old = std::mem::take(state);
        return Ok(if c.notify_on_recovery && old.notified_in_cycle {
            Some(Transition {
                kind: "recovered",
                key: format!("recovered:{}", old.breach_since.unwrap()),
                sustained: 0,
            })
        } else {
            None
        });
    }
    if !e.matched {
        *state = LoadState::default();
        return Ok(None);
    }
    let since = state.breach_since.get_or_insert_with(|| stamp(now));
    let sustained = age(now, Some(since))? / 1000;
    if sustained < i64::from(c.sustain_sec) {
        state.phase = Phase::Pending;
        return Ok(None);
    }
    state.phase = Phase::Alerting;
    state.alerted_at = Some(stamp(now));
    if let Some(until) = cooldown
        && now < parse(until)?
    {
        state.notified_in_cycle = false;
        return Ok(Some(Transition {
            kind: "suppressed",
            key: format!("suppressed:{until}"),
            sustained,
        }));
    }
    state.notified_in_cycle = true;
    Ok(Some(Transition {
        kind: "fired",
        key: format!("fired:{since}"),
        sustained,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]

    fn defaults_and_validation() {
        let c = SystemLoadConfig::decode(&json!({"cpu_percent":100})).unwrap();
        assert!(!c.notify_on_recovery);
        assert_eq!(c.sustain_sec, 60);
        for raw in [
            json!({}),
            json!({"cpu_percent":0}),
            json!({"memory_percent":101}),
            json!({"disk_percent":90,"disk_path":"tmp"}),
            json!({"cpu_percent":90,"extra":true}),
            json!({"cpu_percent":90,"sustain_sec":3601}),
        ] {
            assert!(SystemLoadConfig::decode(&raw).is_err())
        }
    }
    #[test]

    fn all_metrics_must_recover_even_in_any_mode() {
        let mut c =
            SystemLoadConfig::decode(&json!({"cpu_percent":90,"memory_percent":5})).unwrap();
        let sample = |cpu, memory| SystemLoadSample {
            cpu_percent: cpu,
            memory_percent: memory,
            ..Default::default()
        };
        assert!(c.evaluate(sample(90., 3.)).unwrap().matched);
        assert!(!c.evaluate(sample(86., 3.)).unwrap().recovered);
        assert!(!c.evaluate(sample(85., 5.)).unwrap().recovered);
        assert!(c.evaluate(sample(85., 4.99)).unwrap().recovered);
        c.match_mode = MatchMode::All;
        assert!(!c.evaluate(sample(90., 3.)).unwrap().matched);
        assert!(c.evaluate(sample(90., 5.)).unwrap().matched);
    }
    #[tokio::test]
    async fn host_snapshot() {
        let snapshot = sampler::snapshot(Some("/tmp")).await.unwrap();
        assert!(snapshot.sample.cpu_cores > 0 && snapshot.sample.memory_total_bytes > 0);
        for path in ["/", "/tmp"] {
            assert!(
                snapshot
                    .disks
                    .iter()
                    .any(|d| d.path == path && d.total_bytes > 0)
            );
        }
    }
}
