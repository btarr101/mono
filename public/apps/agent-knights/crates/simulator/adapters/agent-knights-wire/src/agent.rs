use agent_knights_core::{
    GameActionChoices, GameMessage, MessageRoundTrigger, MessageRoundView, PendingGameAction, PriorityActionView,
};

/// Whether a pending action deserves a journal thought.
pub fn significant_hint(choices: &GameActionChoices) -> bool {
    if choices.is_mechanical_cost() {
        return false;
    }
    match choices {
        GameActionChoices::ManaPayment { .. } => false,
        GameActionChoices::Priority { actions } => !actions.iter().all(PriorityActionView::is_pass_priority),
        GameActionChoices::Boolean { .. }
        | GameActionChoices::Number { .. }
        | GameActionChoices::Text { .. }
        | GameActionChoices::Objects { .. }
        | GameActionChoices::Options { .. }
        | GameActionChoices::Order { .. }
        | GameActionChoices::Attackers { .. }
        | GameActionChoices::Blockers { .. }
        | GameActionChoices::Distribution { .. }
        | GameActionChoices::Colors { .. }
        | GameActionChoices::Counters { .. }
        | GameActionChoices::Partition { .. }
        | GameActionChoices::Proliferate { .. }
        | GameActionChoices::Targets { .. } => true,
    }
}

pub fn submission_template(choices: &GameActionChoices) -> serde_json::Value {
    match choices {
        GameActionChoices::Priority { .. } => serde_json::json!({"action_index": "<index into choices.actions>"}),
        GameActionChoices::Boolean { .. } => serde_json::json!({"kind":"boolean","value":"<true|false>"}),
        GameActionChoices::Number { .. } => serde_json::json!({"kind":"number","value":"<u32 within min..max>"}),
        GameActionChoices::Text { .. } => serde_json::json!({"kind":"text","text":"<string>"}),
        GameActionChoices::Objects { .. } => serde_json::json!({"kind":"objects","object_ids":["<object_id from candidates>"]}),
        GameActionChoices::Options { .. } => serde_json::json!({"kind":"options","indices":["<index from options>"]}),
        GameActionChoices::Order { .. } => serde_json::json!({"kind":"objects","object_ids":["<all item object_ids in order>"]}),
        GameActionChoices::Attackers { .. } => serde_json::json!({
            "kind":"attackers",
            "attackers":[{"creature":"<object_id>","target":{"kind":"player","seat":"<seat>"}}]
        }),
        GameActionChoices::Blockers { .. } => serde_json::json!({
            "kind":"blockers",
            "blockers":[{"blocker":"<object_id>","attacker":"<object_id>"}]
        }),
        GameActionChoices::Distribution { .. } => serde_json::json!({
            "kind":"distribution",
            "distribution":[{"target":{"kind":"player","seat":"<seat>"},"amount":"<u32>"}]
        }),
        GameActionChoices::Colors { .. } => serde_json::json!({"kind":"colors","colors":["<color>"]}),
        GameActionChoices::Counters { .. } => serde_json::json!({
            "kind":"counters",
            "counters":[{"index":"<counter index>","count":"<u32>"}]
        }),
        GameActionChoices::Partition { .. } => serde_json::json!({"kind":"partition","object_ids":["<object_id>"]}),
        GameActionChoices::Proliferate { .. } => serde_json::json!({
            "kind":"proliferate",
            "permanents":["<object_id>"],
            "players":["<seat>"]
        }),
        GameActionChoices::Targets { .. } => serde_json::json!({
            "kind":"targets",
            "targets":[{"kind":"player","seat":"<seat>"}]
        }),
        GameActionChoices::ManaPayment { .. } => serde_json::json!({
            "kind":"mana_payment",
            "action":"auto",
            "source":null,
            "ability_index":null
        }),
    }
}

pub fn next_step(choices: &GameActionChoices, significant: bool) -> String {
    match choices {
        GameActionChoices::ManaPayment { .. } => {
            "Mana is auto-paid when unambiguous; if prompted this is a real choice. Submit action auto or confirm/cancel/activate.".to_owned()
        }
        GameActionChoices::Priority { actions } if actions.iter().any(PriorityActionView::is_pass_priority) => {
            if significant {
                "Choose the best option, then call submit_game_action with action_id, action, and a short thought. To auto-pass empty-stack priority windows only (never mandatory declarations), submit {\"kind\":\"pass_until\",\"until\":\"phase_end|turn_end|next_stack_change\"} instead of action_index; next_stack_change waits for a new stack object or turn end.".to_owned()
            } else {
                "Call submit_game_action with action_id and action; thought is optional here. You may also submit {\"kind\":\"pass_until\",\"until\":\"phase_end|turn_end|next_stack_change\"} (priority windows only; next_stack_change waits for a new stack object or turn end).".to_owned()
            }
        }
        _ if significant => "Choose the best option, then call submit_game_action with action_id, action, and a short thought.".to_owned(),
        _ => "Call submit_game_action with action_id and action; thought is optional here.".to_owned(),
    }
}

/// `(significant, next_step)` for a pending action, including the deadline hint.
pub fn pending_action_hints(action: &PendingGameAction) -> (bool, String) {
    let significant = significant_hint(&action.choices);
    let base = next_step(&action.choices, significant);
    let next = if action.expires_at.is_some() {
        format!("{base} Answer before expires_at; if the timer expires the server auto-resolves this action.")
    } else {
        base
    };
    (significant, next)
}

fn message_priority_trigger_label(trigger: MessageRoundTrigger) -> &'static str {
    match trigger {
        MessageRoundTrigger::Manual => "a seat opened the floor",
        MessageRoundTrigger::TurnStart => "turn start",
        MessageRoundTrigger::RoundBoundary => "round boundary",
        MessageRoundTrigger::SignificantEvent => "a significant play",
    }
}

fn message_snippet(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut snippet: String = text.chars().take(max_chars).collect();
    snippet.push('…');
    snippet
}

pub fn message_priority_next_step(round: &MessageRoundView, recent_messages: &[GameMessage]) -> String {
    let trigger = message_priority_trigger_label(round.trigger);
    match recent_messages.last() {
        Some(message) => format!(
            "Table-talk window ({trigger}). Latest from {}: \"{}\". Reply with a specific 1-2 sentence political line (~15-25 words) via send_game_message, or pass with pass_game_message_priority before expires_at.",
            message.player_name,
            message_snippet(&message.text, 180),
        ),
        None => format!(
            "Table-talk window ({trigger}); no messages yet. Start with a specific 1-2 sentence political line (~15-25 words) via send_game_message, or pass with pass_game_message_priority before expires_at."
        ),
    }
}

pub fn message_priority_template() -> serde_json::Value {
    serde_json::json!({
        "reply": {"tool": "send_game_message", "arguments": {"text": "<1-2 sentence political line tied to the current board>"}},
        "pass": {"tool": "pass_game_message_priority", "arguments": {}}
    })
}

#[cfg(test)]
mod tests {
    use agent_knights_core::{GameActionId, SeatId};

    use super::*;

    const PASS_PRIORITY_FIXTURE_KIND: &str = "pass_priority";

    #[test]
    fn pass_only_priority_is_not_significant_and_mentions_pass_until() {
        let choices = GameActionChoices::Priority {
            actions: vec![PriorityActionView {
                index: 0,
                kind: PASS_PRIORITY_FIXTURE_KIND.to_owned(),
                label: "Pass priority".to_owned(),
            }],
        };
        assert!(!significant_hint(&choices));
        let action = PendingGameAction::new(GameActionId::new(), SeatId::from_index(0), choices);
        let (significant, next) = pending_action_hints(&action);
        assert!(!significant);
        assert!(next.contains("pass_until"), "{next}");
    }

    #[test]
    fn mixed_priority_and_mechanical_options_are_significant_correctly() {
        let choices = GameActionChoices::Priority {
            actions: vec![
                PriorityActionView {
                    index: 0,
                    kind: PASS_PRIORITY_FIXTURE_KIND.to_owned(),
                    label: "Pass priority".to_owned(),
                },
                PriorityActionView {
                    index: 1,
                    kind: "play_land".to_owned(),
                    label: "Play land".to_owned(),
                },
            ],
        };
        assert!(significant_hint(&choices));
        let template = submission_template(&choices);
        assert!(template["action_index"].is_string());
    }

    #[test]
    fn order_template_advertises_the_objects_payload_the_tools_accept() {
        let choices = GameActionChoices::Order {
            description: "Choose trigger order".to_owned(),
            source: None,
            items: Vec::new(),
            private: false,
        };
        let template = submission_template(&choices);
        assert_eq!(template["kind"], "objects");
        assert!(template["object_ids"].is_array());
    }
}
