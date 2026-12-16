use crate::{TriggerRow, TriggerService, source::DryRunEvaluation};
use pontia_core::{delivery::source_message, untrusted_message::wrap_untrusted_message};

pub(super) fn system_load_body(
    row: &TriggerRow,
    kind: &str,
    e: &DryRunEvaluation,
    sustained: i64,
) -> String {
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
    body.push_str(&format!("Inspect: pontia trigger show {}", row.trigger_id));
    body
}

impl TriggerService {
    pub(crate) fn format_message(
        &self,
        row: &TriggerRow,
        kind: &str,
        raw: &str,
        payload: &serde_json::Value,
    ) -> String {
        let (metadata, external) = if row.source_kind == "system_load" {
            (raw, "")
        } else {
            // Only the renderer can mark a metadata prefix. Unmarked text stays fenced.
            let len = payload["metadata_len"].as_u64().unwrap_or_default() as usize;
            raw.split_at_checked(len).unwrap_or(("", raw))
        };
        let mut body = clean(metadata.trim_end()).replace('<', "&lt;");
        if !body.is_empty()
            && let Some(note) = &row.action_config.note
        {
            body.push_str("\nRule note: ");
            body.push_str(&clean(note).replace('<', "&lt;"));
        }
        if !external.is_empty() {
            if !body.is_empty() {
                body.push('\n');
            }
            let external = clean(external).replace('<', "&lt;");
            body.push_str(&truncate_block(wrap_untrusted_message(&external)));
        }
        source_message(
            "trigger",
            &[
                ("trigger_id", &row.trigger_id),
                ("trigger_name", &clean(&row.name)),
                ("source", &row.source_kind),
                ("event", kind),
            ],
            &body,
        )
    }
}

fn clean(raw: &str) -> String {
    raw.chars()
        .filter(|&c| {
            matches!(c, '\n' | '\t')
                || !(c.is_control()
                    || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect()
}

const LIMIT: usize = 4096;
const TRUNCATED: &str = "\n[truncated]";

fn truncate_block(mut block: String) -> String {
    let count = block.chars().count();
    if count > LIMIT {
        // Preserve the final boundary line and include it in the character limit.
        let end = block.rfind('\n').unwrap();
        let remove = count - LIMIT + TRUNCATED.len();
        let (start, _) = block[..end].char_indices().rev().nth(remove - 1).unwrap();
        block.replace_range(start..end, TRUNCATED);
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_controls_and_bidi_marks() {
        assert_eq!(
            clean(
                "a\0\r\n\t\x1b\x7f\u{85}\u{61c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}b"
            ),
            "a\n\tb"
        );
    }

    #[test]
    fn limits_the_entire_block_in_unicode_characters() {
        let exact = "🔥".repeat(LIMIT - wrap_untrusted_message("").len());
        let block = wrap_untrusted_message(&exact);
        assert_eq!(truncate_block(block.clone()), block);
        let truncated = truncate_block(wrap_untrusted_message(&format!("{exact}🔥")));
        assert_eq!(truncated.chars().count(), LIMIT);
        assert!(truncated.starts_with("-----BEGIN UNTRUSTED MESSAGE-----\n🔥"));
        assert!(truncated.ends_with("🔥\n[truncated]\n-----END UNTRUSTED MESSAGE-----"));
    }
}
