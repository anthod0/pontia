use super::*;
use serde_json::json;

fn interaction(interaction_type: InteractionType, allows_custom_text: bool) -> Interaction {
    Interaction {
        interaction_id: "interaction_test".into(),
        session_id: "session_test".into(),
        turn_id: None,
        interaction_type,
        state: InteractionState::Pending,
        title: "Question".into(),
        description: None,
        options: vec![
            InteractionOption {
                key: "first".into(),
                label: "First".into(),
                intent: InteractionIntent::Positive,
            },
            InteractionOption {
                key: "second".into(),
                label: "Second".into(),
                intent: InteractionIntent::Negative,
            },
        ],
        allows_custom_text,
        response: None,
        requested_at: "2026-11-27T00:00:00Z".into(),
        resolved_at: None,
    }
}

#[test]
fn choice_response_preserves_the_existing_json_shape() {
    let response: InteractionResponse =
        serde_json::from_value(json!({"option_key": "first"})).unwrap();
    assert_eq!(response, InteractionResponse::choice("first"));
    assert_eq!(
        serde_json::to_value(response).unwrap(),
        json!({"option_key": "first"})
    );
}

#[test]
fn extended_responses_round_trip() {
    for value in [
        json!({"custom_text": "Something else"}),
        json!({"option_key": "first", "custom_text": "With details"}),
        json!({"option_keys": ["first", "second"], "custom_text": "Other"}),
        json!({"text": "A free-form answer"}),
    ] {
        let response: InteractionResponse = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(response).unwrap(), value);
    }
}

#[test]
fn interaction_types_round_trip_without_changing_existing_choice_json() {
    let choice = serde_json::to_value(interaction(InteractionType::Choice, false)).unwrap();
    assert_eq!(choice["type"], "choice");
    assert!(choice.get("allows_custom_text").is_none());
    let decoded: Interaction = serde_json::from_value(choice).unwrap();
    assert_eq!(decoded.interaction_type, InteractionType::Choice);
    assert!(!decoded.allows_custom_text);

    let multi = serde_json::to_value(interaction(InteractionType::MultiSelect, true)).unwrap();
    assert_eq!(multi["type"], "multi_select");
    assert_eq!(multi["allows_custom_text"], true);
}

#[test]
fn validates_choice_responses_against_options_and_custom_text_capability() {
    let choice = interaction(InteractionType::Choice, true);
    assert!(valid_response(
        &choice,
        &InteractionResponse::choice("first")
    ));
    assert!(valid_response(
        &choice,
        &InteractionResponse::Choice {
            option_key: None,
            custom_text: Some("Another answer".into()),
        }
    ));
    for (key, text) in [
        (Some("first"), "details".to_owned()),
        (None, "   ".to_owned()),
        (None, "字".repeat(4001)),
    ] {
        assert!(!valid_response(
            &choice,
            &InteractionResponse::Choice {
                option_key: key.map(str::to_owned),
                custom_text: Some(text)
            }
        ));
    }
    assert!(!valid_response(
        &choice,
        &InteractionResponse::choice("missing")
    ));
    assert!(!valid_response(
        &interaction(InteractionType::Choice, false),
        &InteractionResponse::Choice {
            option_key: None,
            custom_text: Some("Another answer".into()),
        }
    ));
}

#[test]
fn validates_multi_select_responses_as_unique_known_choices() {
    let multi = interaction(InteractionType::MultiSelect, true);
    assert!(valid_response(
        &multi,
        &InteractionResponse::MultiSelect {
            option_keys: vec!["first".into(), "second".into()],
            custom_text: None,
        }
    ));
    assert!(valid_response(
        &multi,
        &InteractionResponse::MultiSelect {
            option_keys: vec![],
            custom_text: Some("Another answer".into()),
        }
    ));
    assert!(!valid_response(
        &multi,
        &InteractionResponse::MultiSelect {
            option_keys: vec!["first".into(), "first".into()],
            custom_text: None,
        }
    ));
    assert!(!valid_response(
        &multi,
        &InteractionResponse::MultiSelect {
            option_keys: vec![],
            custom_text: None,
        }
    ));
}

#[test]
fn validates_text_responses_as_non_blank_text() {
    let text = interaction(InteractionType::Text, false);
    assert!(valid_response(
        &text,
        &InteractionResponse::Text {
            text: "Answer".into()
        }
    ));
    assert!(!valid_response(
        &text,
        &InteractionResponse::Text { text: "  ".into() }
    ));
    assert!(!valid_response(
        &text,
        &InteractionResponse::choice("first")
    ));
}
