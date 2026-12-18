use std::collections::HashSet;

use ironsmith::{
    ObjectId, Zone,
    combat_state::AttackTarget,
    decision::{DecisionMaker, LegalAction},
    decisions::{
        context::{AttackersContext, BlockersContext, DistributeContext, PriorityContext, SelectObjectsContext, TargetsContext},
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    game_state::{GameState, Target},
};

#[derive(Clone, Debug, Default)]
pub struct BasicCommanderPolicy;

impl BasicCommanderPolicy {
    pub fn new() -> Self { Self }
}

impl DecisionMaker for BasicCommanderPolicy {
    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        if let Some(land) = ctx.actions.iter().find(|action| match action {
            LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. } => true,
            LegalAction::PassPriority
            | LegalAction::KeepOpeningHand
            | LegalAction::TakeMulligan
            | LegalAction::ChoosePregameTeammate { .. }
            | LegalAction::ContinuePregame
            | LegalAction::BeginGame
            | LegalAction::UsePregameAction { .. }
            | LegalAction::CastSpell { .. }
            | LegalAction::ActivateAbility { .. }
            | LegalAction::ActivateManaAbility { .. }
            | LegalAction::TurnFaceUp { .. }
            | LegalAction::SpecialAction(_)
            | LegalAction::OpenExiledCardForPlay { .. }
            | LegalAction::CastExiledCardFaceDown { .. }
            | LegalAction::ShortcutLoop => false,
        }) {
            return land.clone();
        }

        let best_cast = ctx
            .actions
            .iter()
            .filter_map(|action| match action {
                LegalAction::CastSpell { spell_id, from_zone, .. } => {
                    let mana_value = game
                        .object(*spell_id)
                        .and_then(|object| object.mana_cost.as_ref())
                        .map(|cost| cost.mana_value())
                        .unwrap_or(0);
                    let score = if *from_zone == Zone::Command {
                        10_000 + mana_value
                    } else {
                        mana_value
                    };
                    Some((score, action))
                }
                LegalAction::PassPriority
                | LegalAction::KeepOpeningHand
                | LegalAction::TakeMulligan
                | LegalAction::ChoosePregameTeammate { .. }
                | LegalAction::ContinuePregame
                | LegalAction::BeginGame
                | LegalAction::UsePregameAction { .. }
                | LegalAction::ActivateAbility { .. }
                | LegalAction::PlayLand { .. }
                | LegalAction::PlayLandBackFace { .. }
                | LegalAction::ActivateManaAbility { .. }
                | LegalAction::TurnFaceUp { .. }
                | LegalAction::SpecialAction(_)
                | LegalAction::OpenExiledCardForPlay { .. }
                | LegalAction::CastExiledCardFaceDown { .. }
                | LegalAction::ShortcutLoop => None,
            })
            .max_by_key(|(score, _)| *score);

        if let Some((_, action)) = best_cast {
            return action.clone();
        }

        LegalAction::PassPriority
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let mut targets = Vec::new();
        for requirement in &ctx.requirements {
            let needed = requirement.min_targets;
            if needed == 0 {
                continue;
            }

            let mut candidates = if !requirement.legal_target_sets.is_empty() {
                requirement.legal_target_sets[0].clone()
            } else {
                requirement.legal_targets.clone()
            };
            candidates.sort_by_key(|target| match target {
                Target::Player(player) => *player == ctx.player,
                Target::Object(object) => game.controller_of_id(*object) == Some(ctx.player),
            });
            targets.extend(candidates.into_iter().take(needed));
        }
        targets
    }

    fn decide_objects(&mut self, _game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(selection) = ctx.default_alternative_selection() {
            return selection;
        }
        ctx.candidates
            .iter()
            .filter(|candidate| candidate.legal)
            .map(|candidate| candidate.id)
            .take(ctx.min)
            .collect()
    }

    fn decide_attackers(&mut self, game: &GameState, ctx: &AttackersContext) -> Vec<AttackerDeclaration> {
        let mut declarations = Vec::new();
        for option in &ctx.attacker_options {
            if option.valid_targets.is_empty() {
                continue;
            }
            let target = option
                .valid_targets
                .iter()
                .filter_map(|target| match target {
                    AttackTarget::Player(player) if *player != ctx.player => {
                        Some((game.player(*player).map(|p| p.life).unwrap_or(i32::MAX), target))
                    }
                    AttackTarget::Player(_)
                    | AttackTarget::Planeswalker(_)
                    | AttackTarget::Battle(_)
                    | AttackTarget::Nothing { .. } => None,
                })
                .min_by_key(|(life, _)| *life)
                .map(|(_, target)| target.clone())
                .or_else(|| option.valid_targets.first().cloned());

            if let Some(target) = target {
                declarations.push(AttackerDeclaration {
                    creature: option.creature,
                    target,
                });
            }
        }
        declarations
    }

    fn decide_blockers(&mut self, _game: &GameState, ctx: &BlockersContext) -> Vec<BlockerDeclaration> {
        let mut used = HashSet::new();
        let mut declarations = Vec::new();
        for option in &ctx.blocker_options {
            let needed = option.min_blockers.max(1);
            let available: Vec<_> = option
                .valid_blockers
                .iter()
                .filter(|(id, _)| !used.contains(id))
                .take(needed)
                .collect();
            if available.len() < needed {
                continue;
            }
            for (blocker, _) in available {
                used.insert(*blocker);
                declarations.push(BlockerDeclaration {
                    blocker: *blocker,
                    blocking: option.attacker,
                });
            }
        }
        declarations
    }

    fn decide_distribute(&mut self, _game: &GameState, ctx: &DistributeContext) -> Vec<(Target, u32)> {
        let mut remaining = ctx.total;
        let mut allocation = Vec::new();
        for target in &ctx.targets {
            if remaining < ctx.min_per_target {
                break;
            }
            allocation.push((target.target, ctx.min_per_target));
            remaining -= ctx.min_per_target;
        }
        if remaining > 0 {
            if let Some((_, amount)) = allocation.first_mut() {
                *amount += remaining;
            } else if let Some(target) = ctx.targets.first() {
                allocation.push((target.target, remaining));
            }
        }
        allocation
    }
}
