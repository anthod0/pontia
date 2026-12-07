use pontia_agent_control::SessionOwnership;
use uuid::Uuid;

use crate::identity::BotRole;

impl BotRole {
    pub(crate) fn reference_prefix(self) -> &'static str {
        match self {
            Self::Bot => "main:",
            Self::Helper => "helper:",
            Self::Retrieval => "retrieval:",
            Self::Dreaming => "dreaming:",
        }
    }

    pub(crate) fn bot_reference_prefix(self, bot_id: &str) -> String {
        format!("{}{bot_id}:", self.reference_prefix())
    }

    pub fn new_session_reference(self, bot_id: &str) -> String {
        format!("{}{}", self.bot_reference_prefix(bot_id), Uuid::now_v7())
    }
}

pub(crate) struct BotSessionRef<'a> {
    pub role: BotRole,
    pub bot_id: &'a str,
}

impl<'a> BotSessionRef<'a> {
    pub fn parse(reference: &'a str) -> Option<Self> {
        use BotRole::{Bot, Dreaming, Helper, Retrieval};

        let (role, rest) = [Bot, Helper, Retrieval, Dreaming]
            .into_iter()
            .find_map(|role| Some((role, reference.strip_prefix(role.reference_prefix())?)))?;
        let (bot_id, launch) = rest.split_once(':')?;
        Uuid::parse_str(launch).ok()?;
        (!bot_id.is_empty()).then_some(Self { role, bot_id })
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
