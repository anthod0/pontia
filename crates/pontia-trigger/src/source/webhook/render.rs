use super::*;
use crate::source::rules::{field, valid_path};
use std::fmt::Write;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Format {
    title_field: Option<String>,
    summary_fields: Vec<String>,
}
impl Format {
    pub(super) fn valid(&self) -> bool {
        self.title_field
            .iter()
            .chain(&self.summary_fields)
            .all(|p| valid_path(p))
    }
}
fn bounded(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(8192));
    while serde_json::to_string(&text).unwrap().len() > 8100 {
        text.truncate(text.floor_char_boundary(text.len() * 9 / 10));
    }
    text
}

fn write_field(out: &mut String, path: &str, value: &Value) {
    match value {
        Value::String(text) => writeln!(out, "{path}: {text}"),
        _ => writeln!(out, "{path}: {value}"),
    }
    .unwrap();
}

impl Config {
    pub(super) fn render(&self, metadata: &Metadata, body: &[u8], json: &Value) -> (usize, String) {
        let event = metadata.event;
        let mut out = format!("Event: {event:.256}\n");
        if let Some((_, id)) = metadata.delivery {
            writeln!(out, "Delivery: {id:.256}").unwrap();
        }
        if let Some(t) = metadata.content_type {
            writeln!(out, "Content-Type: {t:.256}").unwrap();
        }
        let metadata_len = out.len();
        let Ok(utf8) = std::str::from_utf8(body) else {
            write!(
                out,
                "{} bytes, SHA-256: {:x}",
                body.len(),
                Sha256::digest(body)
            )
            .unwrap();
            return (metadata_len, bounded(out));
        };
        for path in self
            .format
            .title_field
            .iter()
            .chain(&self.format.summary_fields)
        {
            if let Some(v) = field(json, path) {
                write_field(&mut out, path, v);
            }
            if out.len() > 8192 {
                break;
            }
        }
        if self.format.summary_fields.is_empty() {
            if !json.is_null() {
                write!(out, "{json}").unwrap()
            } else {
                out.push_str(utf8)
            }
        }
        (metadata_len, bounded(out))
    }
}
