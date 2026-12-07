use pontia_agent_control::SessionOwnership;
use uuid::Uuid;

use crate::identity::BotRole;

impl BotRole {
    pub(crate) fn reference_prefix(self) -> &'static str {
        match self {
            Self::Topic => "topic:",
            Self::Bot => "main:",
            Self::Helper => "helper:",
            Self::Retrieval => "retrieval:",
            Self::Dreaming => "dreaming:",
        }
    }

    pub(crate) fn bot_reference_prefix(self, bot_id: &str) -> String {
        format!("{}{bot_id}:", self.reference_prefix())
    }

    /// Creates a reference for a bot-wide role. Topic launches use
    /// [Self::new_topic_session_reference] to bind their topic as well.
    pub fn new_session_reference(self, bot_id: &str) -> String {
        assert_ne!(self, Self::Topic, "Topic sessions require a topic ID");
        format!("{}{}", self.bot_reference_prefix(bot_id), Uuid::now_v7())
    }

    pub fn new_topic_session_reference(bot_id: &str, topic: &str) -> String {
        format!("topic:{bot_id}:{topic}:{}", Uuid::now_v7())
    }
}

pub(crate) struct BotSessionRef<'a> {
    pub role: BotRole,
    pub topic_id: Option<&'a str>,
    pub bot_id: &'a str,
}

impl<'a> BotSessionRef<'a> {
    pub fn parse(reference: &'a str) -> Option<Self> {
        use BotRole::{Bot, Dreaming, Helper, Retrieval, Topic};

        let (role, rest) = [Bot, Helper, Retrieval, Dreaming, Topic]
            .into_iter()
            .find_map(|role| Some((role, reference.strip_prefix(role.reference_prefix())?)))?;
        let (bot_id, launch) = rest.split_once(':')?;
        let (topic_id, launch) = if role == Topic {
            let (topic, launch) = launch.split_once(':')?;
            if topic.is_empty() {
                return None;
            }
            (Some(topic), launch)
        } else {
            (None, launch)
        };
        Uuid::parse_str(launch).ok()?;
        (!bot_id.is_empty()).then_some(Self {
            role,
            bot_id,
            topic_id,
        })
    }

    pub fn from_ownership(owner: &'a SessionOwnership) -> Option<Self> {
        if owner.application_id != "bot" {
            return None;
        }
        Self::parse(&owner.reference)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_role_encodes_its_kind_owner_and_unique_launch_id() {
        for (role, kind) in [
            (BotRole::Bot, "main"),
            (BotRole::Helper, "helper"),
            (BotRole::Retrieval, "retrieval"),
            (BotRole::Dreaming, "dreaming"),
        ] {
            let reference = role.new_session_reference("bot_a");
            let uuid = reference.strip_prefix(&format!("{kind}:bot_a:")).unwrap();
            assert!(Uuid::parse_str(uuid).is_ok());
            assert_ne!(role.new_session_reference("bot_a"), reference);
            let parsed = BotSessionRef::parse(&reference).unwrap();
            assert_eq!((parsed.role, parsed.bot_id), (role, "bot_a"));
        }
    }

    #[test]
    fn topic_reference_requires_an_owner_topic_and_launch() {
        let reference = BotRole::new_topic_session_reference("bot_a", "t1");
        let parsed = BotSessionRef::parse(&reference).unwrap();
        assert_eq!(
            (parsed.role, parsed.bot_id, parsed.topic_id),
            (BotRole::Topic, "bot_a", Some("t1"))
        );
        for invalid in [
            format!("topic:a:{}", Uuid::nil()),
            format!("topic:a::{}", Uuid::nil()),
            format!("topic::t:{}", Uuid::nil()),
            "topic:a:t:old".into(),
        ] {
            assert!(BotSessionRef::parse(&invalid).is_none());
        }
    }

    #[test]
    fn rejects_unknown_kinds_and_malformed_references() {
        let uuid = Uuid::nil();
        for reference in [
            format!("bot_a:{uuid}"),
            format!("unknown:bot_a:{uuid}"),
            format!("helper::{uuid}"),
            format!("dreaming:{uuid}"),
            "retrieval:bot_a:invalid".into(),
            format!("main:a:b:{uuid}"),
        ] {
            assert!(BotSessionRef::parse(&reference).is_none());
        }
    }
}
