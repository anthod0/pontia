use crate::{TriggerRow, source::DryRunEvaluation};
use pontia_core::delivery::source_message;

pub fn message(row: &TriggerRow, kind: &str, e: &DryRunEvaluation, sustained: i64) -> String {
    let s = &e.sample;
    let [a, b, c] = s.load_avg;
    let gib = |n: u64| n as f64 / 1073741824.;
    let mut body = String::new();
    if kind == "test" {
        body.push_str("[TEST FIRE — no real alert state changed]\n")
    }
    body.push_str(&format!(
        "Trigger {kind}: {} ({})\nSource: {}\nHost: {}\nObserved at: {} (sustained {sustained}s)\n",
        row.name, row.trigger_id, row.source_kind, s.hostname, s.sampled_at
    ));
    if !e.breached.is_empty() {
        body.push_str(&format!(
            "Breached metrics:\n- {}\n",
            e.breached.join("\n- ")
        ))
    }
    body.push_str(&format!(
        "Current snapshot:\n- CPU: {:.1}% ({} cores, load avg: {a:.2}, {b:.2}, {c:.2})\n\
         - Memory: {:.1}% ({:.1} / {:.1} GiB)\n",
        s.cpu_percent,
        s.cpu_cores,
        s.memory_percent,
        gib(s.memory_used_bytes),
        gib(s.memory_total_bytes)
    ));
    if let Some(d) = &s.disk {
        body.push_str(&format!(
            "- Disk ({}): {:.1}% ({:.1} / {:.1} GiB)\n",
            d.path,
            d.used_percent,
            gib(d.used_bytes),
            gib(d.total_bytes)
        ))
    }
    if let Some(note) = &row.action_config.note {
        body.push_str(&format!("Rule note: {note}\n"))
    }
    body.push_str(&format!("Inspect: pontia trigger show {}", row.trigger_id));
    source_message(
        "trigger",
        &[
            ("trigger_id", &row.trigger_id),
            ("trigger_name", &row.name),
            ("source", &row.source_kind),
            ("event", kind),
        ],
        &body,
    )
}
