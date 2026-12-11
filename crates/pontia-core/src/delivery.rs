use std::future::Future;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryTarget {
    Session {
        session_id: String,
    },
    Application {
        application_id: String,
        target_id: String,
    },
}

impl DeliveryTarget {
    pub fn bot_topic(bot_id: &str, topic_id: &str) -> Self {
        Self::Application {
            application_id: "bot_topic".into(),
            target_id: format!("{bot_id}:{topic_id}"),
        }
    }

    pub fn as_bot_topic(&self) -> Option<(&str, &str)> {
        let Self::Application {
            application_id,
            target_id,
        } = self
        else {
            return None;
        };
        let (bot, topic) = target_id.split_once(':')?;
        (application_id == "bot_topic"
            && !bot.is_empty()
            && !topic.is_empty()
            && !topic.contains(':'))
        .then_some((bot, topic))
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum DeliveryOutcome {
    Delivered,
    RetryableFailure,
    PermanentFailure,
    Uncertain,
}

pub trait TargetDispatcher: Send + Sync + 'static {
    fn dispatch(
        &self,
        target: &DeliveryTarget,
        input: &str,
    ) -> impl Future<Output = DeliveryOutcome> + Send;
}

/// Format the one-line source header used for injected Session messages.
pub fn source_message(kind: &str, attributes: &[(&str, &str)], body: &str) -> String {
    let mut message = String::from("<source");
    for (name, value) in std::iter::once(("type", kind)).chain(attributes.iter().copied()) {
        message.push(' ');
        message.push_str(name);
        message.push_str("=\"");
        for c in value.chars() {
            match c {
                '&' => message.push_str("&amp;"),
                '"' => message.push_str("&quot;"),
                '<' => message.push_str("&lt;"),
                '>' => message.push_str("&gt;"),
                '\n' => message.push_str("&#10;"),
                '\r' => message.push_str("&#13;"),
                '\t' => message.push_str("&#9;"),
                '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => message.push('\u{fffd}'),
                _ => message.push(c),
            }
        }
        message.push('"');
    }
    message.push_str(" />\n\n");
    message.push_str(body);
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_attributes_stay_on_one_line_and_body_is_verbatim() {
        assert_eq!(
            source_message("bot", &[("sender_name", "A&B\"<>\r\n\t")], "\n <body>&\n"),
            "<source type=\"bot\" sender_name=\"A&amp;B&quot;&lt;&gt;&#13;&#10;&#9;\" />\n\n\n <body>&\n"
        );
    }
}
