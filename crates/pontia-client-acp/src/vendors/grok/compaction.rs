use crate::{
    relay::Observation,
    vendor::{Compaction, ReplayCheckpoint},
};
use serde_json::Value;

pub(crate) const HOOKS: Compaction = Compaction {
    method: "_x.ai/compact_conversation",
    supported: |response| {
        response
            .meta
            .as_ref()
            .and_then(|meta| meta.get("availableCommands")?.as_array())
            .is_some_and(|commands| commands.iter().any(|cmd| cmd["name"] == "compact"))
    },

    observe: |context, frame, _| observe(context, frame),
    command: Some("compact"),
    replay: Some(ReplayCheckpoint {
        method: "_x.ai/session/update",
        parse: |params| {
            let update = &params["update"];
            if params["_meta"]["isReplay"] != true
                || update["sessionUpdate"] != "compaction_checkpoint"
            {
                return None;
            }
            Some((
                update["checkpoint_id"].as_str()?.into(),
                update["created_at"].as_str()?.into(),
            ))
        },
    }),
    separator: None,
};
// Grok uses different methods for live facts and session/load replay. Replay is
// read by the timeline and must never settle a current operation.
pub(crate) fn observe(context: &mut Value, frame: &Value) -> Option<Observation> {
    let params = &frame["params"];
    let pending = &context["compaction"];
    let manual = pending["operation"].as_str();
    let observation = if frame.get("method").is_none() {
        let operation = manual?;
        if frame["id"] != pending["request_id"] {
            return None;
        }
        // The native terminal notification normally arrives before the response.
        // The command cannot confirm a checkpoint from an empty response alone.
        Observation::CompactionFailed {
            operation: operation.into(),
            manual: true,
            aborted: false,
            message: frame["error"]["message"]
                .as_str()
                .unwrap_or("Grok returned without confirming compaction")
                .into(),
        }
    } else {
        if frame["method"] != "_x.ai/session_notification"
            || params["sessionId"] != context["native"]
            || params["_meta"]["isReplay"] == true
        {
            return None;
        }
        let update = &params["update"];
        let kind = update["sessionUpdate"].as_str()?;
        if !matches!(
            kind,
            "auto_compact_completed" | "auto_compact_failed" | "auto_compact_cancelled"
        ) {
            return None;
        }
        let native_id = params["_meta"]["eventId"].as_str()?;
        let operation = manual
            .map(str::to_owned)
            .unwrap_or_else(|| format!("grok:{native_id}"));
        if kind == "auto_compact_completed" {
            Observation::Compacted {
                operation,
                manual: manual.is_some(),
                native_compaction_id: Some(native_id.into()),
                tokens_before: update["tokens_before"].as_u64(),
                tokens_after: update["tokens_after"].as_u64(),
            }
        } else {
            let aborted = kind == "auto_compact_cancelled";
            Observation::CompactionFailed {
                operation,
                manual: manual.is_some(),
                aborted,
                message: update["error"]
                    .as_str()
                    .unwrap_or(if aborted {
                        "Grok cancelled compaction"
                    } else {
                        "Grok reported a compaction error"
                    })
                    .into(),
            }
        }
    };
    if manual.is_some() {
        context["compaction"] = Value::Null;
    }
    Some(observation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_live_native_evidence_can_complete_a_compaction() {
        let mut context =
            json!({"native":"session","compaction":{"operation":"manual","request_id":1}});
        let mut frame = json!({"method":"_x.ai/session_notification","params":{
            "sessionId":"another","_meta":{"eventId":"42"},"update":{"sessionUpdate":"auto_compact_completed","tokens_before":100,"tokens_after":100}
        }});
        assert!(observe(&mut context, &frame).is_none());
        frame["params"]["sessionId"] = json!("session");
        frame["params"]["_meta"]["isReplay"] = json!(true);
        assert!(observe(&mut context, &frame).is_none());
        assert!(matches!(
            observe(&mut context, &json!({"id":1,"result":{}})),
            Some(Observation::CompactionFailed {
                manual: true,
                aborted: false,
                ..
            })
        ));
        frame["params"]["_meta"]["isReplay"] = json!(false);
        assert!(matches!(observe(&mut context, &frame),
            Some(Observation::Compacted { manual:false, operation, tokens_before:Some(100), tokens_after:Some(100), .. }) if operation == "grok:42"));
    }
}
