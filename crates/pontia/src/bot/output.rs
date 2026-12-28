use serde_json::Value;
use std::fmt::Write;

pub(super) fn continuation(endpoint: &str, input: &Value, data: &Value) -> Option<String> {
    let (mut command, query) = if endpoint == "session-messages" && input.get("item_id").is_some() {
        let offset = data.get("next_offset")?.as_u64()?;
        let mut query = input.clone();
        query["offset"] = offset.into();
        ("pontia bot session-messages item".to_owned(), query)
    } else if endpoint == "session-messages" {
        let next = data.get("next").filter(|next| !next.is_null())?;
        ("pontia bot session-messages".to_owned(), next.clone())
    } else if endpoint == "helper" && input["action"] == "check" {
        let next = data
            .get("messages")?
            .get("next")
            .filter(|next| !next.is_null())?;
        ("pontia bot helper check".to_owned(), next.clone())
    } else if endpoint == "memory"
        && (input["action"] == "neighbors" || input["action"] == "pending")
    {
        let cursor = data.get("next_cursor").filter(|cursor| !cursor.is_null())?;
        let mut next = input["input"].clone();
        next["after"] = cursor.clone();
        (
            format!("pontia bot memory {}", input["action"].as_str().unwrap()),
            next,
        )
    } else if endpoint == "memory" && input["action"] == "search" {
        let cursor = data["chat"]["next_before"].as_str()?;
        let mut next = input["input"].clone();
        next["scope"] = "chat".into();
        next["before"] = cursor.into();
        ("pontia bot memory search".to_owned(), next)
    } else if endpoint == "topic/list" || endpoint == "chat-history" {
        let cursor = data.get("next_before").filter(|cursor| !cursor.is_null())?;
        let mut next = input.clone();
        next.as_object_mut().unwrap().remove("action");
        next["before"] = cursor.clone();
        (
            if endpoint == "topic/list" {
                "pontia bot topic list"
            } else if input["action"] == "search" {
                "pontia bot chat-history search"
            } else {
                "pontia bot chat-history"
            }
            .to_owned(),
            next,
        )
    } else {
        return None;
    };
    for (key, value) in query.as_object().expect("continuation query is an object") {
        if value.is_null() {
            continue;
        }
        let flag = if key == "categories" {
            "category".to_owned()
        } else {
            key.replace('_', "-")
        };
        if let Some(enabled) = value.as_bool() {
            if enabled {
                write!(command, " --{flag}").unwrap();
            }
        } else if let Some(values) = value.as_array() {
            for value in values {
                argument(&mut command, &flag, value);
            }
        } else {
            argument(&mut command, &flag, value);
        }
    }
    Some(command)
}

fn argument(command: &mut String, flag: &str, value: &Value) {
    let value = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => unreachable!("continuation arguments are strings or numbers"),
    };
    // Single-quote every value so opaque client locators remain literal shell arguments.
    write!(command, " --{flag}='{}'", value.replace('\'', "'\\''")).unwrap();
}
