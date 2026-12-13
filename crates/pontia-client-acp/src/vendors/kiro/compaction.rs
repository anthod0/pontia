use super::info;
use crate::relay::Observation;
use serde_json::Value;

pub(crate) const HOOKS: crate::vendor::Compaction = crate::vendor::Compaction {
    method: "_kiro/session/compact",
    supported: |response| {
        response
            .agent_capabilities
            .meta
            .as_ref()
            .and_then(|meta| meta.get("kiro")?["extensionMethods"].as_array())
            .is_some_and(|methods| {
                methods
                    .iter()
                    .any(|method| method == "_kiro/session/compact")
            })
    },

    observe: compaction,
    command: None,
    replay: None,
    separator: Some(|update, replay| {
        info(update).is_some_and(|info| {
            if replay {
                info["kind"] == "summarization_separator" && info["replay"] == true
            } else {
                info["kind"] == "summarization_completed" && info["replay"] != true
            }
        })
    }),
};

fn compaction(
    context: &mut Value,
    frame: &Value,
    automatic: &mut Option<String>,
) -> Option<Observation> {
    let pending = &context["compaction"];
    let manual = pending["operation"].as_str();
    if frame.get("method").is_none() {
        let operation = manual?;
        if frame["id"] != pending["request_id"] {
            return None;
        }
        let observation = if frame["result"]["success"] == true {
            Observation::Compacted {
                operation: operation.into(),
                manual: true,
                native_compaction_id: None,
                tokens_before: None,
                tokens_after: None,
            }
        } else {
            Observation::CompactionFailed {
                operation: operation.into(),
                manual: true,
                aborted: false,
                message: frame["error"]["message"]
                    .as_str()
                    .or_else(|| frame["result"]["error"].as_str())
                    .unwrap_or("Kiro did not confirm compaction")
                    .into(),
            }
        };
        context["compaction"] = Value::Null;
        return Some(observation);
    }

    // Kiro sends the summary notification before answering a manual request.
    // Only its matching response settles that operation.
    let params = &frame["params"];
    if manual.is_some()
        || frame["method"] != "session/update"
        || params["sessionId"] != context["native"]
    {
        return None;
    }
    let info = info(&params["update"])?;
    if info["replay"] == true {
        return None;
    }
    let failed = match info["kind"].as_str()? {
        "summarization_started" if automatic.is_none() => {
            let operation = new_operation();
            *automatic = Some(operation.clone());
            return Some(Observation::CompactionStarted {
                operation,
                manual: false,
            });
        }
        "summarization_completed" => None,
        "summarization_failed" => Some(
            info["summarization"]["error"]
                .as_str()
                .or_else(|| info["error"].as_str())
                .unwrap_or("Kiro reported a compaction error")
                .into(),
        ),
        _ => return None,
    };
    let operation = automatic.take().unwrap_or_else(new_operation);
    Some(match failed {
        Some(message) => Observation::CompactionFailed {
            operation,
            manual: false,
            aborted: false,
            message,
        },
        None => Observation::Compacted {
            operation,
            manual: false,
            native_compaction_id: None,
            tokens_before: None,
            tokens_after: None,
        },
    })
}

fn new_operation() -> String {
    format!("kiro:{}", pontia_core::ids::new_event_id())
}
