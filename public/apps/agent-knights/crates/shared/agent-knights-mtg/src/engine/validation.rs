use agent_knights_core::{ActionRejection, GameObjectId, InvalidAttackersReason};
use ironsmith::{
    CombatError, GameLoopError, PlayerId, ResponseError, TriggerQueue, apply_attacker_declarations, apply_blocker_declarations,
    decisions::spec::{AttackerDeclaration, BlockerDeclaration},
    engine::prelude::GameState,
};

use crate::decision::EngineReply;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionValidation {
    None,
    Attackers,
    Blockers,
}

pub fn validate_reply(
    game: &GameState,
    player: PlayerId,
    validation: DecisionValidation,
    reply: &EngineReply,
) -> Result<(), ActionRejection> {
    match validation {
        DecisionValidation::None => Ok(()),
        DecisionValidation::Attackers => match reply {
            EngineReply::Attackers(declarations) => validate_attacker_declarations(game, declarations),
            EngineReply::Priority(_)
            | EngineReply::PassUntil(_)
            | EngineReply::Boolean(_)
            | EngineReply::Number(_)
            | EngineReply::Text(_)
            | EngineReply::Objects(_)
            | EngineReply::Options(_)
            | EngineReply::Targets(_)
            | EngineReply::Blockers(_)
            | EngineReply::Distribution(_)
            | EngineReply::Colors(_)
            | EngineReply::Counters(_)
            | EngineReply::Partition(_)
            | EngineReply::Proliferate(_)
            | EngineReply::ManaPayment(_) => Err(ActionRejection::WrongResponseType),
        },
        DecisionValidation::Blockers => match reply {
            EngineReply::Blockers(declarations) => validate_blocker_declarations(game, player, declarations),
            EngineReply::Priority(_)
            | EngineReply::PassUntil(_)
            | EngineReply::Boolean(_)
            | EngineReply::Number(_)
            | EngineReply::Text(_)
            | EngineReply::Objects(_)
            | EngineReply::Options(_)
            | EngineReply::Targets(_)
            | EngineReply::Attackers(_)
            | EngineReply::Distribution(_)
            | EngineReply::Colors(_)
            | EngineReply::Counters(_)
            | EngineReply::Partition(_)
            | EngineReply::Proliferate(_)
            | EngineReply::ManaPayment(_) => Err(ActionRejection::WrongResponseType),
        },
    }
}

fn validate_attacker_declarations(game: &GameState, declarations: &[AttackerDeclaration]) -> Result<(), ActionRejection> {
    let mut trial_game = game.clone();
    let mut trial_combat = game.combat.clone().unwrap_or_default();
    let mut trial_triggers = TriggerQueue::new();
    let declarations: Vec<ironsmith::AttackerDeclaration> = declarations
        .iter()
        .map(|declaration| ironsmith::AttackerDeclaration {
            creature: declaration.creature,
            target: declaration.target.clone(),
        })
        .collect();
    apply_attacker_declarations(&mut trial_game, &mut trial_combat, &mut trial_triggers, &declarations)
        .map_err(|error| rejection_from_game_loop(error, false))
}

fn validate_blocker_declarations(
    game: &GameState,
    player: PlayerId,
    declarations: &[BlockerDeclaration],
) -> Result<(), ActionRejection> {
    let mut trial_game = game.clone();
    let mut trial_combat = game.combat.clone().unwrap_or_default();
    let mut trial_triggers = TriggerQueue::new();
    let declarations: Vec<ironsmith::BlockerDeclaration> = declarations
        .iter()
        .map(|declaration| ironsmith::BlockerDeclaration {
            blocker: declaration.blocker,
            blocking: declaration.blocking,
        })
        .collect();
    apply_blocker_declarations(&mut trial_game, &mut trial_combat, &mut trial_triggers, &declarations, player)
        .map_err(|error| rejection_from_game_loop(error, true))
}

fn rejection_from_game_loop(error: GameLoopError, blockers: bool) -> ActionRejection {
    match error {
        GameLoopError::ResponseError(response) => match response {
            ResponseError::InvalidAttackers(message) => ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::Other { message },
            },
            ResponseError::InvalidBlockers(message) => ActionRejection::InvalidBlockers { message },
            ResponseError::InvalidTargets(message) => ActionRejection::InvalidTargets { message },
            ResponseError::IllegalChoice(message) => ActionRejection::IllegalChoice { message },
            ResponseError::WrongResponseType => ActionRejection::WrongResponseType,
            ResponseError::NoDecisionPending => ActionRejection::NoDecisionPending,
        },
        GameLoopError::CombatError(combat) if blockers => ActionRejection::InvalidBlockers {
            message: combat.to_string(),
        },
        GameLoopError::CombatError(combat) => match combat {
            CombatError::MustAttackNotDeclared(creature) => ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::MustAttackNotDeclared {
                    creature: GameObjectId::from_raw(creature.0),
                },
            },
            other => ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::Other {
                    message: other.to_string(),
                },
            },
        },
        other if blockers => ActionRejection::InvalidBlockers {
            message: other.to_string(),
        },
        other => ActionRejection::InvalidAttackers {
            reason: InvalidAttackersReason::Other {
                message: other.to_string(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatched_reply_types_are_rejected() {
        let game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let player = PlayerId::from_index(0);
        assert_eq!(
            validate_reply(&game, player, DecisionValidation::Attackers, &EngineReply::Boolean(true)),
            Err(ActionRejection::WrongResponseType)
        );
        assert_eq!(
            validate_reply(&game, player, DecisionValidation::Blockers, &EngineReply::Boolean(true)),
            Err(ActionRejection::WrongResponseType)
        );
        assert_eq!(
            validate_reply(&game, player, DecisionValidation::None, &EngineReply::Boolean(true)),
            Ok(())
        );
    }

    #[test]
    fn unrecognized_engine_failures_become_rejections_instead_of_acceptance() {
        let error = GameLoopError::ResponseError(ResponseError::InvalidAttackers("rejected".to_owned()));
        match rejection_from_game_loop(error, false) {
            ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::Other { message },
            } => assert_eq!(message, "rejected"),
            other => panic!("expected invalid attackers rejection, got {other:?}"),
        }
    }
}
