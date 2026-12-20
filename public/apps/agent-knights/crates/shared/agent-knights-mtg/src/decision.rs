use agent_knights_core::{
    AttackTargetInput, AttackTargetView, AttackerInput, AttackerOptionView, BlockerInput, BlockerOptionView,
    CounterAllocationInput, CounterOptionView, DistributeTargetView, DistributionInput, GameActionChoices, GameActionPayload,
    GameObjectId, ManaActivationView, ManaPaymentAction, ManaPaymentInput, ObjectOptionView, OptionView, PlayerOptionView,
    PriorityActionView, ProliferateInput, SeatId, SelectableObjectView, TargetInput, TargetRequirementView, TargetView,
};
use ironsmith::{
    ObjectId, PlayerId,
    color::Color,
    combat_state::AttackTarget,
    decision::LegalAction,
    decisions::{
        ProliferateResponse,
        context::{
            AttackersContext, BlockersContext, BooleanContext, ColorsContext, CountersContext, DistributeContext,
            ManaPaymentContext, NumberContext, OrderContext, PartitionContext, PriorityContext, ProliferateContext,
            SelectObjectsContext, SelectOptionsContext, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    game_state::{GameState, Target},
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};

use crate::error::{MtgError, MtgResult};

#[derive(Clone, Debug)]
pub enum EngineReply {
    Priority(LegalAction),
    Boolean(bool),
    Number(u32),
    Text(String),
    Objects(Vec<ObjectId>),
    Options(Vec<usize>),
    Targets(Vec<Target>),
    Attackers(Vec<AttackerDeclaration>),
    Blockers(Vec<BlockerDeclaration>),
    Distribution(Vec<(Target, u32)>),
    Colors(Vec<Color>),
    Counters(Vec<(CounterType, u32)>),
    Partition(Vec<ObjectId>),
    Proliferate(ProliferateResponse),
    ManaPayment(ManaPaymentResponse),
}

#[derive(Clone, Copy, Default)]
pub struct ReplyContext<'a> {
    pub priority: Option<&'a PriorityContext>,
    pub counters: Option<&'a CountersContext>,
    pub mana_payment: Option<&'a ManaPaymentContext>,
}

pub fn choices_priority(game: &GameState, ctx: &PriorityContext) -> GameActionChoices {
    let actions = ctx
        .actions
        .iter_with_labels()
        .enumerate()
        .map(|(index, (action, label))| PriorityActionView {
            index,
            kind: legal_action_kind(action).to_owned(),
            label: label.to_owned(),
        })
        .collect();
    let _ = game;
    GameActionChoices::Priority { actions }
}

pub fn choices_boolean(game: &GameState, ctx: &BooleanContext) -> GameActionChoices {
    GameActionChoices::Boolean {
        description: ctx.description.clone(),
        can_accept: ctx.can_accept,
        source: ctx.source.map(|id| GameObjectId::from_raw(id.0).to_string()),
        source_name: ctx
            .source_name
            .clone()
            .or_else(|| ctx.source.and_then(|id| object_name(game, id))),
    }
}

pub fn choices_number(game: &GameState, ctx: &NumberContext) -> GameActionChoices {
    GameActionChoices::Number {
        description: ctx.description.clone(),
        min: ctx.min,
        max: ctx.max,
        is_x_value: ctx.is_x_value,
        source: ctx.source.and_then(|id| object_name(game, id)),
    }
}

pub fn choices_text(game: &GameState, ctx: &TextInputContext) -> GameActionChoices {
    GameActionChoices::Text {
        description: ctx.description.clone(),
        placeholder: ctx.placeholder.clone(),
        initial_value: ctx.initial_value.clone(),
        require_known_value: ctx.require_known_value,
        allowed_names: ctx.allowed_names.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
    }
}

pub fn choices_objects(game: &GameState, ctx: &SelectObjectsContext) -> GameActionChoices {
    GameActionChoices::Objects {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        candidates: ctx
            .candidates
            .iter()
            .map(|candidate| SelectableObjectView {
                object_id: GameObjectId::from_raw(candidate.id.0),
                name: candidate.name.clone(),
                legal: candidate.legal,
            })
            .collect(),
        min: ctx.min,
        max: ctx.max,
        allow_partial_completion: ctx.allow_partial_completion,
    }
}

pub fn choices_options(game: &GameState, ctx: &SelectOptionsContext) -> GameActionChoices {
    GameActionChoices::Options {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        options: ctx
            .options
            .iter()
            .map(|option| OptionView {
                index: option.index,
                description: option.description.clone(),
                legal: option.legal,
                point_cost: option.point_cost,
                repeatable: option.repeatable,
                max_count: option.max_count,
            })
            .collect(),
        min: ctx.min,
        max: ctx.max,
    }
}

pub fn choices_order(game: &GameState, ctx: &OrderContext) -> GameActionChoices {
    GameActionChoices::Order {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        items: ctx
            .items
            .iter()
            .map(|(id, name)| ObjectOptionView {
                object_id: GameObjectId::from_raw(id.0),
                name: name.clone(),
            })
            .collect(),
        private: ctx.private,
    }
}

pub fn choices_attackers(game: &GameState, ctx: &AttackersContext) -> GameActionChoices {
    let options = ctx
        .attacker_options
        .iter()
        .map(|option| AttackerOptionView {
            creature: ObjectOptionView {
                object_id: GameObjectId::from_raw(option.creature.0),
                name: option.creature_name.clone(),
            },
            valid_targets: option
                .valid_targets
                .iter()
                .filter_map(|target| attack_target_view(game, target))
                .collect(),
            must_attack: option.must_attack,
        })
        .collect();
    GameActionChoices::Attackers { options }
}

pub fn choices_blockers(game: &GameState, ctx: &BlockersContext) -> GameActionChoices {
    let _ = game;
    let options = ctx
        .blocker_options
        .iter()
        .map(|option| BlockerOptionView {
            attacker: ObjectOptionView {
                object_id: GameObjectId::from_raw(option.attacker.0),
                name: option.attacker_name.clone(),
            },
            valid_blockers: option
                .valid_blockers
                .iter()
                .map(|(id, name)| ObjectOptionView {
                    object_id: GameObjectId::from_raw(id.0),
                    name: name.clone(),
                })
                .collect(),
            min_blockers: option.min_blockers,
        })
        .collect();
    GameActionChoices::Blockers { options }
}

pub fn choices_distribution(game: &GameState, ctx: &DistributeContext) -> GameActionChoices {
    GameActionChoices::Distribution {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        total: ctx.total,
        min_per_target: ctx.min_per_target,
        targets: ctx
            .targets
            .iter()
            .map(|target| DistributeTargetView {
                target: target_view(game, target.target),
                name: target.name.clone(),
            })
            .collect(),
    }
}

/// Resolve a color choice only when the constraints leave exactly one answer.
pub fn auto_color_choice(ctx: &ColorsContext) -> Option<Vec<Color>> {
    if ctx.count == 0 {
        return Some(Vec::new());
    }
    let available = ctx.available_colors.clone().unwrap_or_else(|| Color::ALL.to_vec());
    if available.len() == 1 {
        return Some(vec![available[0]; ctx.count as usize]);
    }
    if ctx.distinct_colors && available.len() == ctx.count as usize {
        return Some(available);
    }
    None
}

pub fn choices_colors(game: &GameState, ctx: &ColorsContext) -> GameActionChoices {
    let available_colors = ctx
        .available_colors
        .clone()
        .unwrap_or_else(|| Color::ALL.to_vec())
        .into_iter()
        .map(|color| color.name().to_owned())
        .collect();
    GameActionChoices::Colors {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        count: ctx.count,
        same_color: ctx.same_color,
        distinct_colors: ctx.distinct_colors,
        available_colors,
    }
}

pub fn choices_counters(game: &GameState, ctx: &CountersContext) -> GameActionChoices {
    GameActionChoices::Counters {
        target: target_view(game, ctx.target),
        target_name: ctx.target_name.clone(),
        min_total: ctx.min_total,
        max_total: ctx.max_total,
        available: ctx
            .available_counters
            .iter()
            .enumerate()
            .map(|(index, (counter, count))| CounterOptionView {
                index,
                name: format!("{counter:?}"),
                description: counter.description().into_owned(),
                available: *count,
            })
            .collect(),
        source: ctx.source.and_then(|id| object_name(game, id)),
    }
}

pub fn choices_partition(game: &GameState, ctx: &PartitionContext) -> GameActionChoices {
    GameActionChoices::Partition {
        description: ctx.description.clone(),
        source: ctx.source.and_then(|id| object_name(game, id)),
        cards: ctx
            .cards
            .iter()
            .map(|(id, name)| ObjectOptionView {
                object_id: GameObjectId::from_raw(id.0),
                name: name.clone(),
            })
            .collect(),
        primary_label: ctx.primary_label.clone(),
        secondary_label: ctx.secondary_label.clone(),
    }
}

pub fn choices_proliferate(game: &GameState, ctx: &ProliferateContext) -> GameActionChoices {
    let _ = game;
    GameActionChoices::Proliferate {
        permanents: ctx
            .eligible_permanents
            .iter()
            .map(|(id, name)| ObjectOptionView {
                object_id: GameObjectId::from_raw(id.0),
                name: name.clone(),
            })
            .collect(),
        players: ctx
            .eligible_players
            .iter()
            .map(|(player, name)| PlayerOptionView {
                seat: SeatId::from_index(player.index()),
                name: name.clone(),
            })
            .collect(),
    }
}

pub fn choices_targets(game: &GameState, ctx: &TargetsContext) -> GameActionChoices {
    let requirements = ctx
        .requirements
        .iter()
        .map(|requirement| TargetRequirementView {
            description: requirement.description.clone(),
            min_targets: requirement.min_targets,
            max_targets: requirement.max_targets,
            legal_targets: requirement
                .legal_targets
                .iter()
                .map(|target| target_view(game, *target))
                .collect(),
            legal_target_sets: requirement
                .legal_target_sets
                .iter()
                .map(|set| set.iter().map(|target| target_view(game, *target)).collect())
                .collect(),
            additional_target_budget: requirement.additional_target_budget,
        })
        .collect();
    GameActionChoices::Targets {
        context: ctx.context.clone(),
        source: object_name(game, ctx.source),
        requirements,
    }
}

pub fn auto_mana_payment_response(plan: &ironsmith::mana_payment::ManaPaymentPlan) -> ManaPaymentResponse {
    if plan.payable {
        // Confirm executes the whole proposed plan (including its activations).
        // Activating steps one at a time can derail multi-source/color-choice payments.
        return ManaPaymentResponse::Confirm {
            plan_id: plan.id,
            request_hash: plan.request_hash,
        };
    }
    if let Some(step) = plan.mana_ability_steps.first() {
        return ManaPaymentResponse::Activate {
            source: step.source,
            ability_index: step.ability_index,
        };
    }
    ManaPaymentResponse::Cancel
}

pub fn is_unambiguous_mana_plan(plan: &ironsmith::mana_payment::ManaPaymentPlan) -> bool {
    plan.life_to_pay == 0 && plan.warnings.is_empty()
}

pub fn choices_mana_payment(game: &GameState, ctx: &ManaPaymentContext) -> GameActionChoices {
    GameActionChoices::ManaPayment {
        subject: ctx.subject.clone(),
        source: object_name(game, ctx.source),
        payable: ctx.plan.payable,
        plan_id: ctx.plan.id,
        request_hash: ctx.plan.request_hash,
        life_to_pay: ctx.plan.life_to_pay,
        mana_ability_steps: ctx
            .plan
            .mana_ability_steps
            .iter()
            .map(|step| ManaActivationView {
                source: GameObjectId::from_raw(step.source.0),
                source_name: object_name(game, step.source),
                ability_index: step.ability_index,
            })
            .collect(),
        warnings: ctx.plan.warnings.iter().map(|warning| format!("{warning:?}")).collect(),
    }
}

pub fn to_engine_reply(payload: GameActionPayload, ctx: ReplyContext<'_>) -> MtgResult<EngineReply> {
    match payload {
        GameActionPayload::Priority { action_index } => {
            let priority = ctx
                .priority
                .ok_or_else(|| MtgError::InvalidAction("priority action requires a priority context".to_owned()))?;
            let action = priority
                .actions
                .get(action_index)
                .cloned()
                .ok_or_else(|| MtgError::InvalidAction(format!("priority action index {action_index} is out of range")))?;
            Ok(EngineReply::Priority(action))
        }
        GameActionPayload::Boolean(value) => Ok(EngineReply::Boolean(value)),
        GameActionPayload::Number(value) => Ok(EngineReply::Number(value)),
        GameActionPayload::Text(value) => Ok(EngineReply::Text(value)),
        GameActionPayload::Objects(ids) => Ok(EngineReply::Objects(ids.into_iter().map(object_id).collect())),
        GameActionPayload::Options(options) => Ok(EngineReply::Options(options)),
        GameActionPayload::Targets(targets) => Ok(EngineReply::Targets(targets.into_iter().map(target).collect())),
        GameActionPayload::Attackers(attackers) => Ok(EngineReply::Attackers(
            attackers
                .into_iter()
                .map(|AttackerInput { creature, target }| AttackerDeclaration {
                    creature: object_id(creature),
                    target: attack_target(target),
                })
                .collect(),
        )),
        GameActionPayload::Blockers(blockers) => Ok(EngineReply::Blockers(
            blockers
                .into_iter()
                .map(|BlockerInput { blocker, attacker }| BlockerDeclaration {
                    blocker: object_id(blocker),
                    blocking: object_id(attacker),
                })
                .collect(),
        )),
        GameActionPayload::Distribution(distribution) => Ok(EngineReply::Distribution(
            distribution
                .into_iter()
                .map(
                    |DistributionInput {
                         target: target_input,
                         amount,
                     }| (target(target_input), amount),
                )
                .collect(),
        )),
        GameActionPayload::Colors(colors) => {
            let mut converted = Vec::with_capacity(colors.len());
            for name in colors {
                let normalized = name.to_ascii_lowercase();
                let color = Color::from_mana_code_or_name(&normalized)
                    .ok_or_else(|| MtgError::InvalidAction(format!("unknown color '{name}'")))?;
                converted.push(color);
            }
            Ok(EngineReply::Colors(converted))
        }
        GameActionPayload::Counters(allocations) => {
            let counters = ctx
                .counters
                .ok_or_else(|| MtgError::InvalidAction("counter allocation requires a counters context".to_owned()))?;
            let mut converted = Vec::with_capacity(allocations.len());
            for CounterAllocationInput { index, count } in allocations {
                let (counter, _) = counters
                    .available_counters
                    .get(index)
                    .ok_or_else(|| MtgError::InvalidAction(format!("counter index {index} is out of range")))?;
                converted.push((*counter, count));
            }
            Ok(EngineReply::Counters(converted))
        }
        GameActionPayload::Partition(ids) => Ok(EngineReply::Partition(ids.into_iter().map(object_id).collect())),
        GameActionPayload::Proliferate(ProliferateInput { permanents, players }) => {
            Ok(EngineReply::Proliferate(ProliferateResponse {
                permanents: permanents.into_iter().map(object_id).collect(),
                players: players.into_iter().map(player_id).collect(),
            }))
        }
        GameActionPayload::ManaPayment(ManaPaymentInput {
            action,
            source,
            ability_index,
        }) => {
            let mana = ctx
                .mana_payment
                .ok_or_else(|| MtgError::InvalidAction("mana payment requires a mana payment context".to_owned()))?;
            let response = match action {
                ManaPaymentAction::Confirm => {
                    if !mana.plan.payable {
                        return Err(MtgError::InvalidAction("mana payment plan is not payable".to_owned()));
                    }
                    ManaPaymentResponse::Confirm {
                        plan_id: mana.plan.id,
                        request_hash: mana.plan.request_hash,
                    }
                }
                ManaPaymentAction::Cancel => ManaPaymentResponse::Cancel,
                ManaPaymentAction::Activate => match (source, ability_index) {
                    (Some(source), Some(ability_index)) => ManaPaymentResponse::Activate {
                        source: object_id(source),
                        ability_index,
                    },
                    _ => {
                        return Err(MtgError::InvalidAction(
                            "activate mana payment requires source and ability_index".to_owned(),
                        ));
                    }
                },
                ManaPaymentAction::Auto => auto_mana_payment_response(&mana.plan),
            };
            Ok(EngineReply::ManaPayment(response))
        }
    }
}

pub fn legal_action_kind(action: &LegalAction) -> &'static str {
    match action {
        LegalAction::PassPriority => "pass_priority",
        LegalAction::KeepOpeningHand => "keep_opening_hand",
        LegalAction::TakeMulligan => "take_mulligan",
        LegalAction::ChoosePregameTeammate { .. } => "choose_pregame_teammate",
        LegalAction::ContinuePregame => "continue_pregame",
        LegalAction::BeginGame => "begin_game",
        LegalAction::UsePregameAction { .. } => "use_pregame_action",
        LegalAction::CastSpell { .. } => "cast_spell",
        LegalAction::ActivateAbility { .. } => "activate_ability",
        LegalAction::PlayLand { .. } => "play_land",
        LegalAction::PlayLandBackFace { .. } => "play_land_back_face",
        LegalAction::ActivateManaAbility { .. } => "activate_mana_ability",
        LegalAction::TurnFaceUp { .. } => "turn_face_up",
        LegalAction::SpecialAction(_) => "special_action",
        LegalAction::OpenExiledCardForPlay { .. } => "open_exiled_card_for_play",
        LegalAction::CastExiledCardFaceDown { .. } => "cast_exiled_card_face_down",
        LegalAction::ShortcutLoop => "shortcut_loop",
    }
}

fn object_id(id: GameObjectId) -> ObjectId { ObjectId::from_raw(id.raw()) }

fn player_id(seat: SeatId) -> PlayerId { PlayerId::from_index(seat.index() as u8) }

fn target(input: TargetInput) -> Target {
    match input {
        TargetInput::Player { seat } => Target::Player(player_id(seat)),
        TargetInput::Object { object_id: id } => Target::Object(object_id(id)),
    }
}

fn attack_target(input: AttackTargetInput) -> AttackTarget {
    match input {
        AttackTargetInput::Player { seat } => AttackTarget::Player(player_id(seat)),
        AttackTargetInput::Planeswalker { object_id: id } => AttackTarget::Planeswalker(object_id(id)),
        AttackTargetInput::Battle { object_id: id } => AttackTarget::Battle(object_id(id)),
    }
}

fn target_view(game: &GameState, target: Target) -> TargetView {
    match target {
        Target::Player(player) => TargetView::Player {
            seat: SeatId::from_index(player.index()),
            name: player_name(game, player),
        },
        Target::Object(id) => TargetView::Object {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, id).unwrap_or_else(|| format!("object {}", id.0)),
        },
    }
}

fn attack_target_view(game: &GameState, target: &AttackTarget) -> Option<AttackTargetView> {
    match target {
        AttackTarget::Player(player) => Some(AttackTargetView::Player {
            seat: SeatId::from_index(player.index()),
            name: player_name(game, *player),
        }),
        AttackTarget::Planeswalker(id) => Some(AttackTargetView::Planeswalker {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, *id).unwrap_or_else(|| "planeswalker".to_owned()),
        }),
        AttackTarget::Battle(id) => Some(AttackTargetView::Battle {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, *id).unwrap_or_else(|| "battle".to_owned()),
        }),
        AttackTarget::Nothing { .. } => None,
    }
}

fn object_name(game: &GameState, id: ObjectId) -> Option<String> { game.object(id).map(|object| object.name.to_string()) }

fn player_name(game: &GameState, player: PlayerId) -> String {
    game.player(player)
        .map(|player| player.name.clone())
        .unwrap_or_else(|| format!("Seat {}", player.index() + 1))
}

#[cfg(test)]
mod tests {
    use agent_knights_core::ProliferateInput as CoreProliferateInput;
    use ironsmith::decisions::context::{SelectableObject, SelectableOption};

    use super::*;

    fn game() -> GameState { GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40) }

    #[test]
    fn converts_simple_choice_contexts() {
        let game = game();
        let boolean = choices_boolean(
            &game,
            &BooleanContext::new(PlayerId::from_index(0), None, "Keep opening hand?"),
        );
        match boolean {
            GameActionChoices::Boolean {
                description, can_accept, ..
            } => {
                assert_eq!(description, "Keep opening hand?");
                assert!(can_accept);
            }
            other => panic!("unexpected choices: {other:?}"),
        }

        let number = choices_number(&game, &NumberContext::new(PlayerId::from_index(0), None, 0, 5, "Choose X"));
        match number {
            GameActionChoices::Number { min, max, .. } => {
                assert_eq!(min, 0);
                assert_eq!(max, 5);
            }
            other => panic!("unexpected choices: {other:?}"),
        }

        let colors = choices_colors(
            &game,
            &ColorsContext::any_color(PlayerId::from_index(0), None, 1, false, false),
        );
        match colors {
            GameActionChoices::Colors {
                count, available_colors, ..
            } => {
                assert_eq!(count, 1);
                assert_eq!(available_colors.len(), 5);
            }
            other => panic!("unexpected choices: {other:?}"),
        }
    }

    #[test]
    fn converts_object_and_option_choices() {
        let game = game();
        let objects = choices_objects(
            &game,
            &SelectObjectsContext::new(
                PlayerId::from_index(0),
                None,
                "Discard a card",
                vec![SelectableObject::new(ObjectId::from_raw(7), "Forest")],
                0,
                Some(1),
            ),
        );
        match objects {
            GameActionChoices::Objects { candidates, .. } => {
                assert_eq!(candidates.len(), 1);
                assert_eq!(candidates[0].object_id.raw(), 7);
            }
            other => panic!("unexpected choices: {other:?}"),
        }

        let options = choices_options(
            &game,
            &SelectOptionsContext::new(
                PlayerId::from_index(0),
                None,
                "Choose a mode",
                vec![SelectableOption::new(1, "Mode one")],
                1,
                1,
            ),
        );
        match options {
            GameActionChoices::Options { options, .. } => {
                assert_eq!(options.len(), 1);
                assert_eq!(options[0].index, 1);
            }
            other => panic!("unexpected choices: {other:?}"),
        }
    }

    #[test]
    fn converts_payloads_without_context() {
        let reply = to_engine_reply(GameActionPayload::Boolean(true), ReplyContext::default()).unwrap();
        match reply {
            EngineReply::Boolean(true) => {}
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(GameActionPayload::Number(3), ReplyContext::default()).unwrap();
        match reply {
            EngineReply::Number(3) => {}
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(GameActionPayload::Text("Sol Ring".to_owned()), ReplyContext::default()).unwrap();
        match reply {
            EngineReply::Text(text) => assert_eq!(text, "Sol Ring"),
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Objects(vec![GameObjectId::from_raw(2)]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Objects(ids) => assert_eq!(ids[0].0, 2),
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Targets(vec![TargetInput::Player {
                seat: SeatId::from_index(1),
            }]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Targets(targets) => assert_eq!(targets, vec![Target::Player(PlayerId::from_index(1))]),
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Attackers(vec![AttackerInput {
                creature: GameObjectId::from_raw(4),
                target: AttackTargetInput::Player {
                    seat: SeatId::from_index(1),
                },
            }]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Attackers(attackers) => {
                assert_eq!(attackers[0].creature.0, 4);
                assert_eq!(attackers[0].target, AttackTarget::Player(PlayerId::from_index(1)));
            }
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Blockers(vec![BlockerInput {
                blocker: GameObjectId::from_raw(5),
                attacker: GameObjectId::from_raw(6),
            }]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Blockers(blockers) => {
                assert_eq!(blockers[0].blocker.0, 5);
                assert_eq!(blockers[0].blocking.0, 6);
            }
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Distribution(vec![DistributionInput {
                target: TargetInput::Object {
                    object_id: GameObjectId::from_raw(8),
                },
                amount: 2,
            }]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Distribution(distribution) => {
                assert_eq!(distribution[0].1, 2);
                assert_eq!(distribution[0].0, Target::Object(ObjectId::from_raw(8)));
            }
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Colors(vec!["W".to_owned(), "Blue".to_owned()]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Colors(colors) => assert_eq!(colors, vec![Color::White, Color::Blue]),
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Partition(vec![GameObjectId::from_raw(9)]),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Partition(ids) => assert_eq!(ids[0].0, 9),
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(
            GameActionPayload::Proliferate(CoreProliferateInput {
                permanents: vec![GameObjectId::from_raw(10)],
                players: vec![SeatId::from_index(1)],
            }),
            ReplyContext::default(),
        )
        .unwrap();
        match reply {
            EngineReply::Proliferate(response) => {
                assert_eq!(response.permanents[0].0, 10);
                assert_eq!(response.players[0].index(), 1);
            }
            other => panic!("unexpected reply: {other:?}"),
        }
    }

    #[test]
    fn converts_context_bound_payloads() {
        let counters = CountersContext::new(
            PlayerId::from_index(0),
            None,
            Target::Player(PlayerId::from_index(0)),
            "Alice",
            0,
            1,
            vec![(CounterType::PlusOnePlusOne, 2)],
        );
        let reply = to_engine_reply(
            GameActionPayload::Counters(vec![CounterAllocationInput { index: 0, count: 1 }]),
            ReplyContext {
                counters: Some(&counters),
                ..ReplyContext::default()
            },
        )
        .unwrap();
        match reply {
            EngineReply::Counters(counters) => assert_eq!(counters, vec![(CounterType::PlusOnePlusOne, 1)]),
            other => panic!("unexpected reply: {other:?}"),
        }

        let game = game();
        let priority = PriorityContext::new(&game, PlayerId::from_index(0), vec![LegalAction::PassPriority]).unwrap();
        let reply = to_engine_reply(
            GameActionPayload::Priority { action_index: 0 },
            ReplyContext {
                priority: Some(&priority),
                ..ReplyContext::default()
            },
        )
        .unwrap();
        match reply {
            EngineReply::Priority(LegalAction::PassPriority) => {}
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(GameActionPayload::Options(vec![2, 3]), ReplyContext::default()).unwrap();
        match reply {
            EngineReply::Options(options) => assert_eq!(options, vec![2, 3]),
            other => panic!("unexpected reply: {other:?}"),
        }
    }

    #[test]
    fn rejects_wrong_context_and_invalid_values() {
        assert!(to_engine_reply(GameActionPayload::Priority { action_index: 0 }, ReplyContext::default()).is_err());
        assert!(to_engine_reply(GameActionPayload::Colors(vec!["Purple".to_owned()]), ReplyContext::default()).is_err());
        assert!(
            to_engine_reply(
                GameActionPayload::Proliferate(CoreProliferateInput {
                    permanents: vec![],
                    players: vec![]
                }),
                ReplyContext::default()
            )
            .is_ok()
        );
    }
}
