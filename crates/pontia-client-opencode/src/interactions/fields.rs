use pontia_agent_control::interactions::{
    InteractionInput, InteractionIntent, InteractionOption, InteractionResponse,
};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct FieldBase {
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    when: Vec<When>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct When {
    key: String,
    op: WhenOperation,
    value: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WhenOperation {
    Eq,
    Ne,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConditionState {
    Active,
    Inactive,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct FormOption {
    value: String,
    label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum FormField {
    String {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        options: Option<Vec<FormOption>>,
        #[serde(default)]
        custom: bool,
        #[serde(default)]
        default: Option<String>,
    },
    Multiselect {
        #[serde(flatten)]
        base: FieldBase,
        options: Vec<FormOption>,
        #[serde(default)]
        custom: bool,
        #[serde(default)]
        default: Option<Vec<String>>,
    },
    Number {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        minimum: Option<f64>,
        #[serde(default)]
        maximum: Option<f64>,
        #[serde(default)]
        default: Option<f64>,
    },
    Integer {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        minimum: Option<f64>,
        #[serde(default)]
        maximum: Option<f64>,
        #[serde(default)]
        default: Option<f64>,
    },
    Boolean {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        default: Option<bool>,
    },
    External {
        key: String,
        url: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
}

impl FormField {
    pub(super) fn key(&self) -> &str {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => &base.key,
            Self::External { key, .. } => key,
        }
    }

    pub(super) fn title(&self) -> &str {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => base.title.as_deref().unwrap_or(&base.key),
            Self::External { key, title, .. } => title.as_deref().unwrap_or(key),
        }
    }

    pub(super) fn hidden(&self) -> bool {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => base.hidden,
            Self::External { .. } => false,
        }
    }

    pub(super) fn condition_state(&self, answers: &Map<String, Value>) -> ConditionState {
        let conditions = match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => &base.when,
            Self::External { .. } => return ConditionState::Active,
        };
        if conditions
            .iter()
            .any(|condition| !answers.contains_key(&condition.key))
        {
            return ConditionState::Inactive;
        }
        if conditions.iter().all(|condition| {
            let Some(answer) = answers.get(&condition.key) else {
                return false;
            };
            let matched = answer
                .as_array()
                .is_some_and(|values| values.iter().any(|value| value == &condition.value))
                || answer == &condition.value;
            match condition.op {
                WhenOperation::Eq => matched,
                WhenOperation::Ne => !matched,
            }
        }) {
            ConditionState::Active
        } else {
            ConditionState::Inactive
        }
    }

    pub(super) fn description(&self, form_title: &str) -> String {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => match &base.description {
                Some(detail) => format!("{form_title}: {detail}"),
                None => form_title.to_owned(),
            },
            Self::External {
                url, description, ..
            } => match description {
                Some(detail) => format!("{form_title}: {detail}\n{url}"),
                None => format!("{form_title}: {url}"),
            },
        }
    }

    pub(super) fn default_answer(&self) -> Option<Value> {
        match self {
            Self::String { default, .. } => default.clone().map(Value::String),
            Self::Multiselect { default, .. } => default.clone().map(|value| json!(value)),
            Self::Number { default, .. } | Self::Integer { default, .. } => default
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number),
            Self::Boolean { default, .. } => default.map(Value::Bool),
            Self::External { .. } => None,
        }
    }

    pub(super) fn input(&self) -> InteractionInput {
        let options = |items: &[FormOption]| {
            items
                .iter()
                .map(|option| InteractionOption {
                    key: option.value.clone(),
                    label: option.label.clone(),
                    intent: InteractionIntent::Positive,
                })
                .collect()
        };
        match self {
            Self::String {
                options: Some(items),
                custom,
                ..
            } => InteractionInput::Choice {
                options: options(items),
                allows_custom_text: *custom,
            },
            Self::Multiselect {
                options: items,
                custom,
                ..
            } => InteractionInput::MultiSelect {
                options: options(items),
                allows_custom_text: *custom,
            },
            Self::Boolean { .. } => InteractionInput::Choice {
                options: vec![
                    InteractionOption {
                        key: "true".into(),
                        label: "Yes".into(),
                        intent: InteractionIntent::Positive,
                    },
                    InteractionOption {
                        key: "false".into(),
                        label: "No".into(),
                        intent: InteractionIntent::Negative,
                    },
                ],
                allows_custom_text: false,
            },
            _ => InteractionInput::Text,
        }
    }

    pub(super) fn answer(&self, response: &InteractionResponse) -> Result<Value> {
        match (self, response) {
            (
                Self::String {
                    options: Some(_), ..
                },
                InteractionResponse::Choice {
                    option_key,
                    custom_text,
                },
            ) => custom_text
                .as_ref()
                .or(option_key.as_ref())
                .cloned()
                .map(Value::String)
                .ok_or_else(|| Error::Domain("OpenCode string choice requires an answer".into())),
            (
                Self::Multiselect { .. },
                InteractionResponse::MultiSelect {
                    option_keys,
                    custom_text,
                },
            ) => {
                let mut values = option_keys.clone();
                if let Some(custom) = custom_text {
                    values.push(custom.clone());
                }
                Ok(json!(values))
            }
            (
                Self::Boolean { .. },
                InteractionResponse::Choice {
                    option_key,
                    custom_text: None,
                },
            ) => match option_key.as_deref() {
                Some("true") => Ok(json!(true)),
                Some("false") => Ok(json!(false)),
                _ => Err(Error::Domain(
                    "OpenCode boolean field requires yes or no".into(),
                )),
            },
            (Self::String { options: None, .. }, InteractionResponse::Text { text }) => {
                Ok(json!(text))
            }
            (
                Self::Number {
                    minimum, maximum, ..
                },
                InteractionResponse::Text { text },
            ) => number(text, false, *minimum, *maximum),
            (
                Self::Integer {
                    minimum, maximum, ..
                },
                InteractionResponse::Text { text },
            ) => number(text, true, *minimum, *maximum),
            (Self::External { .. }, InteractionResponse::Text { .. }) => Ok(json!(true)),
            _ => Err(Error::Domain(
                "Response does not match the OpenCode form field".into(),
            )),
        }
    }
}

fn number(text: &str, integer: bool, minimum: Option<f64>, maximum: Option<f64>) -> Result<Value> {
    let value: f64 = text
        .parse()
        .map_err(|_| Error::Domain("OpenCode form field requires a number".into()))?;
    if !value.is_finite() || integer && value.fract() != 0.0 {
        return Err(Error::Domain(if integer {
            "OpenCode form field requires an integer".into()
        } else {
            "OpenCode form field requires a finite number".into()
        }));
    }
    if minimum.is_some_and(|minimum| value < minimum)
        || maximum.is_some_and(|maximum| value > maximum)
    {
        return Err(Error::Domain(
            "OpenCode form field answer is outside the allowed range".into(),
        ));
    }
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| Error::Domain("OpenCode form field requires a finite number".into()))
}
