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

use super::diagnostics::Diagnostics;

#[derive(Clone, Debug, Default)]
pub struct BasicCommanderPolicy {
    trace: Option<PolicyTrace>,
}

#[derive(Clone, Debug)]
struct PolicyTrace {
    label: String,
    diagnostics: Diagnostics,
    priority_steps: u64,
}

impl BasicCommanderPolicy {
    pub fn new() -> Self { Self::default() }

    pub fn with_trace(label: &str, diagnostics: Diagnostics) -> Self {
        Self {
            trace: Some(PolicyTrace {
                label: label.to_string(),
                diagnostics,
                priority_steps: 0,
            }),
        }
    }

    fn trace_line(&self, message: impl FnOnce() -> String) {
        if let Some(trace) = &self.trace {
            trace.diagnostics.log(format!("{} {}", trace.label, message()));
        }
    }

    fn trace_priority(&mut self, game: &GameState, ctx: &PriorityContext, chosen: &LegalAction) {
        let Some(trace) = &mut self.trace else {
            return;
        };
        trace.priority_steps += 1;
        let log_step = match chosen {
            LegalAction::PassPriority => trace.priority_steps % 100 == 0,
            LegalAction::KeepOpeningHand
            | LegalAction::TakeMulligan
            | LegalAction::ChoosePregameTeammate { .. }
            | LegalAction::ContinuePregame
            | LegalAction::BeginGame
            | LegalAction::UsePregameAction { .. }
            | LegalAction::CastSpell { .. }
            | LegalAction::ActivateAbility { .. }
            | LegalAction::PlayLand { .. }
            | LegalAction::PlayLandBackFace { .. }
            | LegalAction::ActivateManaAbility { .. }
            | LegalAction::TurnFaceUp { .. }
            | LegalAction::SpecialAction(_)
            | LegalAction::OpenExiledCardForPlay { .. }
            | LegalAction::CastExiledCardFaceDown { .. }
            | LegalAction::ShortcutLoop => true,
        };
        if !log_step {
            return;
        }
        trace.diagnostics.log(format!(
            "{} policy priority turn={} player={} actions={} step={} choose={}",
            trace.label,
            game.turn.turn_number,
            ctx.player.index(),
            ctx.actions.len(),
            trace.priority_steps,
            describe_priority_action(game, chosen)
        ));
    }
}

impl DecisionMaker for BasicCommanderPolicy {
    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        let chosen = if let Some(land) = ctx.actions.iter().find(|action| match action {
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
            land.clone()
        } else {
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
            match best_cast {
                Some((_, action)) => action.clone(),
                None => LegalAction::PassPriority,
            }
        };

        self.trace_priority(game, ctx, &chosen);
        chosen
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
        self.trace_line(|| {
            format!(
                "policy targets turn={} player={} context={:?} requirements={} chosen={}",
                game.turn.turn_number,
                ctx.player.index(),
                ctx.context,
                ctx.requirements.len(),
                targets.len()
            )
        });
        targets
    }

    fn decide_objects(&mut self, game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let selection = ctx.default_alternative_selection().unwrap_or_else(|| {
            ctx.candidates
                .iter()
                .filter(|candidate| candidate.legal)
                .map(|candidate| candidate.id)
                .take(ctx.min)
                .collect()
        });
        self.trace_line(|| {
            format!(
                "policy objects turn={} player={} candidates={} chosen={}",
                game.turn.turn_number,
                ctx.player.index(),
                ctx.candidates.len(),
                selection.len()
            )
        });
        selection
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
        self.trace_line(|| {
            format!(
                "policy attackers turn={} player={} options={} chosen={}",
                game.turn.turn_number,
                ctx.player.index(),
                ctx.attacker_options.len(),
                declarations.len()
            )
        });
        declarations
    }

    fn decide_blockers(&mut self, game: &GameState, ctx: &BlockersContext) -> Vec<BlockerDeclaration> {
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
        self.trace_line(|| {
            format!(
                "policy blockers turn={} player={} options={} chosen={}",
                game.turn.turn_number,
                ctx.player.index(),
                ctx.blocker_options.len(),
                declarations.len()
            )
        });
        declarations
    }

    fn decide_distribute(&mut self, game: &GameState, ctx: &DistributeContext) -> Vec<(Target, u32)> {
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
        self.trace_line(|| {
            format!(
                "policy distribute turn={} player={} total={} targets={} chosen={}",
                game.turn.turn_number,
                ctx.player.index(),
                ctx.total,
                ctx.targets.len(),
                allocation.len()
            )
        });
        allocation
    }
}

fn describe_priority_action(game: &GameState, action: &LegalAction) -> String {
    let object_name = |id: ObjectId| {
        game.object(id)
            .map(|object| object.name.to_string())
            .unwrap_or_else(|| format!("object {}", id.0))
    };
    match action {
        LegalAction::PassPriority => "PassPriority".to_string(),
        LegalAction::KeepOpeningHand => "KeepOpeningHand".to_string(),
        LegalAction::TakeMulligan => "TakeMulligan".to_string(),
        LegalAction::ChoosePregameTeammate { player } => {
            format!("ChoosePregameTeammate(seat={})", player.index())
        }
        LegalAction::ContinuePregame => "ContinuePregame".to_string(),
        LegalAction::BeginGame => "BeginGame".to_string(),
        LegalAction::UsePregameAction { card_id, ability_index } => {
            format!("UsePregameAction({}#{ability_index})", object_name(*card_id))
        }
        LegalAction::CastSpell { spell_id, from_zone, .. } => {
            format!("CastSpell({} from {from_zone:?})", object_name(*spell_id))
        }
        LegalAction::ActivateAbility { source, ability_index } => {
            format!("ActivateAbility({}#{ability_index})", object_name(*source))
        }
        LegalAction::PlayLand { land_id } => format!("PlayLand({})", object_name(*land_id)),
        LegalAction::PlayLandBackFace { land_id } => format!("PlayLandBackFace({})", object_name(*land_id)),
        LegalAction::ActivateManaAbility { source, ability_index } => {
            format!("ActivateManaAbility({}#{ability_index})", object_name(*source))
        }
        LegalAction::TurnFaceUp { creature_id, .. } => format!("TurnFaceUp({})", object_name(*creature_id)),
        LegalAction::SpecialAction(special) => format!("SpecialAction({special:?})"),
        LegalAction::OpenExiledCardForPlay { card_id, .. } => {
            format!("OpenExiledCardForPlay({})", object_name(*card_id))
        }
        LegalAction::CastExiledCardFaceDown { card_id, .. } => {
            format!("CastExiledCardFaceDown({})", object_name(*card_id))
        }
        LegalAction::ShortcutLoop => "ShortcutLoop".to_string(),
    }
}
