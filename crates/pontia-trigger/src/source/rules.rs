use serde::Deserialize;
use serde_json::Value;
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    #[default]
    All,
    Any,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    path: String,
    op: Op,
    #[serde(default, deserialize_with = "operand")]
    value: Option<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    Eq,
    Ne,
    In,
    NotIn,
    Prefix,
    Contains,
    Exists,
}

pub(super) fn valid_path(path: &str) -> bool {
    path.split('.').count() <= 8
        && path.split('.').all(|key| {
            !key.is_empty()
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
}
pub(super) fn field<'a>(json: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(json, |v, k| v.get(k))
}
// Preserve an explicit JSON null while rejecting an omitted operand.
fn operand<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
impl Rule {
    fn matches(&self, json: &Value) -> bool {
        let Some(v) = field(json, &self.path) else {
            return false;
        };
        let Some(value) = &self.value else {
            return matches!(self.op, Op::Exists);
        };
        let pair = v.as_str().zip(value.as_str());
        match self.op {
            Op::Exists => true,
            Op::Eq => v == value,
            Op::Ne => v != value,
            Op::In | Op::NotIn => value
                .as_array()
                .is_some_and(|a| a.contains(v) == matches!(self.op, Op::In)),
            Op::Prefix => pair.is_some_and(|(a, b)| a.starts_with(b)),
            Op::Contains => {
                pair.is_some_and(|(a, b)| a.to_lowercase().contains(&b.to_lowercase()))
                    || v.as_array().is_some_and(|a| {
                        a.iter().any(|item| {
                            item == value
                                || item
                                    .as_str()
                                    .zip(value.as_str())
                                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                        })
                    })
            }
        }
    }
}

pub(super) fn valid(rules: &[Rule]) -> bool {
    rules.len() <= 16
        && rules.iter().all(|r| {
            valid_path(&r.path)
                && match r.op {
                    Op::In | Op::NotIn => r.value.as_ref().is_some_and(Value::is_array),
                    Op::Prefix => r.value.as_ref().is_some_and(Value::is_string),
                    Op::Exists => true,
                    _ => r.value.is_some(),
                }
        })
}

pub(super) fn matches(rules: &[Rule], mode: &Mode, json: &Value) -> bool {
    rules.is_empty()
        || match mode {
            Mode::All => rules.iter().all(|r| r.matches(json)),
            Mode::Any => rules.iter().any(|r| r.matches(json)),
        }
}
