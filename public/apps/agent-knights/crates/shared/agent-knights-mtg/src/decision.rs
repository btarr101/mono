use agent_knights_core::{
    AcceptedGameAction, AttackTargetInput, AttackTargetView, AttackerInput, AttackerOptionView, BlockerInput, BlockerOptionView,
    ColorConstraint, CounterAllocationInput, CounterOptionView, DistributeTargetView, DistributionInput, GameActionChoices,
    GameActionPayload, GameObjectId, ManaActivationView, ManaPaymentAction, ManaPaymentInput, ObjectOptionView, OptionView,
    PassUntil, PlayerOptionView, PriorityActionView, ProliferateInput, SeatId, SelectableObjectView, TargetInput,
    TargetRequirementView, TextRule,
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
            SelectObjectsContext, SelectOptionsContext, SelectableObject, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    game_state::{GameState, Target},
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};

use crate::{
    error::{InvalidActionReason, MtgError, MtgResult},
    naming::{object_name, player_name, target_view},
};

#[derive(Clone, Debug)]
pub enum EngineReply {
    Priority(LegalAction),
    PassUntil(PassUntil),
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

/// Resolve a boolean only when declining is the sole legal answer.
pub fn auto_boolean_choice(ctx: &BooleanContext) -> Option<bool> { (!ctx.can_accept).then_some(false) }

/// Resolve a number only when the range collapses to one value.
pub fn auto_number_choice(ctx: &NumberContext) -> Option<u32> { (ctx.min == ctx.max).then_some(ctx.min) }

/// Resolve a known-name text choice only when one allowed name survives exclusions.
pub fn auto_text_choice(ctx: &TextInputContext) -> Option<String> {
    if !ctx.require_known_value {
        return None;
    }
    let names = ctx.allowed_names.as_ref()?;
    let mut candidates = names
        .iter()
        .filter(|name| !ctx.excluded_names.iter().any(|excluded| excluded.eq_ignore_ascii_case(name)));
    let first = candidates.next()?;
    candidates.next().is_none().then(|| first.clone())
}

/// Resolve an object selection only when the bounds leave exactly one answer.
pub fn auto_objects_choice(ctx: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if ctx.require_explicit_choice || ctx.private_gate.is_some() || ctx.automatic_public_reveal {
        return None;
    }
    if ctx.min == 0 && ctx.max == Some(0) {
        return Some(Vec::new());
    }
    if ctx.allow_partial_completion || !ctx.alternatives.is_empty() {
        return None;
    }
    let legal: Vec<ObjectId> = ctx
        .candidates
        .iter()
        .filter(|candidate| candidate.legal)
        .map(|candidate| candidate.id)
        .collect();
    if ctx.min == 1 && legal.len() == 1 && ctx.max.map_or(true, |max| max >= 1) {
        return Some(legal);
    }
    if let Some(max) = ctx.max {
        if ctx.min == max && ctx.min == legal.len() {
            return Some(legal);
        }
    }
    None
}

/// Resolve an option selection only when the bounds leave exactly one answer.
pub fn auto_options_choice(ctx: &SelectOptionsContext) -> Option<Vec<usize>> {
    if ctx.min == 0 && ctx.max == 0 {
        return Some(Vec::new());
    }
    let legal: Vec<&ironsmith::decisions::context::SelectableOption> = ctx.options.iter().filter(|option| option.legal).collect();
    if legal.is_empty() {
        return (ctx.min == 0).then(Vec::new);
    }
    if ctx.min == 0 || legal.len() != 1 {
        return None;
    }
    let option = legal[0];
    let repeat_cap = if option.repeatable {
        let count_cap = option.max_count.map_or(usize::MAX, |max| max as usize);
        ctx.max.min(count_cap)
    } else {
        ctx.max.min(1)
    };
    if ctx.min <= repeat_cap && ctx.min == repeat_cap {
        return Some(vec![option.index; ctx.min]);
    }
    None
}

pub fn auto_order_choice(ctx: &OrderContext) -> Option<Vec<ObjectId>> {
    (ctx.items.len() <= 1).then(|| ctx.items.iter().map(|(id, _)| *id).collect())
}

pub fn auto_attackers_choice(ctx: &AttackersContext) -> Option<Vec<AttackerDeclaration>> {
    let none_legal = ctx.attacker_options.is_empty() || ctx.attacker_options.iter().all(|option| option.valid_targets.is_empty());
    none_legal.then(Vec::new)
}

pub fn auto_blockers_choice(ctx: &BlockersContext) -> Option<Vec<BlockerDeclaration>> {
    let none_legal = ctx.blocker_options.is_empty() || ctx.blocker_options.iter().all(|option| option.valid_blockers.is_empty());
    none_legal.then(Vec::new)
}

pub fn auto_distribution_choice(ctx: &DistributeContext) -> Option<Vec<(Target, u32)>> {
    if ctx.total == 0 {
        return Some(Vec::new());
    }
    if ctx.targets.len() == 1 {
        let target = &ctx.targets[0];
        if ctx.total >= ctx.min_per_target {
            return Some(vec![(target.target, ctx.total)]);
        }
        return None;
    }
    let target_count = u32::try_from(ctx.targets.len()).ok()?;
    if target_count > 0 && ctx.total == ctx.min_per_target.saturating_mul(target_count) {
        return Some(ctx.targets.iter().map(|target| (target.target, ctx.min_per_target)).collect());
    }
    None
}

pub fn auto_counters_choice(ctx: &CountersContext) -> Option<Vec<(CounterType, u32)>> {
    let available: Vec<(CounterType, u32)> = ctx
        .available_counters
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(counter, count)| (*counter, *count))
        .collect();
    if available.is_empty() {
        return (ctx.min_total == 0).then(Vec::new);
    }
    if ctx.min_total != ctx.max_total {
        return None;
    }
    let total: u64 = available.iter().map(|(_, count)| u64::from(*count)).sum();
    if ctx.min_total == total {
        return Some(available);
    }
    if available.len() == 1 {
        let (counter, _) = available[0];
        return u32::try_from(ctx.min_total).ok().map(|count| vec![(counter, count)]);
    }
    None
}

pub fn auto_partition_choice(ctx: &PartitionContext) -> Option<Vec<ObjectId>> { ctx.cards.is_empty().then(Vec::new) }

pub fn auto_proliferate_choice(ctx: &ProliferateContext) -> Option<ProliferateResponse> {
    (ctx.eligible_permanents.is_empty() && ctx.eligible_players.is_empty()).then(ProliferateResponse::default)
}

/// Resolve a target selection only when every requirement has one forced answer.
pub fn auto_targets_choice(ctx: &TargetsContext) -> Option<Vec<Target>> {
    let mut selected = Vec::new();
    for requirement in &ctx.requirements {
        if !requirement.legal_target_sets.is_empty() {
            if requirement.legal_target_sets.len() != 1 {
                return None;
            }
            let set = &requirement.legal_target_sets[0];
            let allowed = set.len() >= requirement.min_targets && requirement.max_targets.map_or(true, |max| set.len() <= max);
            if !allowed {
                return None;
            }
            selected.extend(set.iter().copied());
            continue;
        }

        let candidates = &requirement.legal_targets;
        if candidates.is_empty() {
            if requirement.min_targets == 0 {
                continue;
            }
            return None;
        }
        if requirement.min_targets == 0 {
            return None;
        }
        let all_required =
            requirement.min_targets == candidates.len() && requirement.max_targets.map_or(true, |max| max >= candidates.len());
        let single_required =
            requirement.min_targets == 1 && candidates.len() == 1 && requirement.max_targets.map_or(true, |max| max >= 1);
        if all_required || single_required {
            selected.extend(candidates.iter().copied());
            continue;
        }
        return None;
    }
    Some(selected)
}

pub fn choices_priority(ctx: &PriorityContext) -> GameActionChoices {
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
    GameActionChoices::Priority { actions }
}

pub fn choices_boolean(game: &GameState, ctx: &BooleanContext) -> GameActionChoices {
    let source_name = ctx
        .source_name
        .clone()
        .or_else(|| ctx.source.and_then(|id| object_name(game, id)));
    GameActionChoices::Boolean {
        description: ctx.description.clone(),
        can_accept: ctx.can_accept,
        source: source_name.clone(),
        source_name,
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
    let rule = match ctx.require_known_value {
        true => TextRule::KnownNames(ctx.allowed_names.clone().unwrap_or_default()),
        false => TextRule::Any,
    };
    GameActionChoices::Text {
        description: ctx.description.clone(),
        placeholder: ctx.placeholder.clone(),
        initial_value: ctx.initial_value.clone(),
        rule,
        source: ctx.source.and_then(|id| object_name(game, id)),
    }
}

/// Drop candidates whose objects are gone or owned by a player who left the game.
pub fn filter_live_object_candidates(game: &GameState, ctx: &SelectObjectsContext) -> Option<SelectObjectsContext> {
    let live: Vec<SelectableObject> = ctx
        .candidates
        .iter()
        .filter(|candidate| {
            game.object(candidate.id)
                .is_some_and(|object| game.player(object.owner).is_some_and(|player| player.is_in_game()))
        })
        .cloned()
        .collect();
    if live.len() == ctx.candidates.len() {
        return None;
    }
    let live_ids: Vec<ObjectId> = live.iter().map(|candidate| candidate.id).collect();
    let mut filtered = ctx.clone();
    filtered.candidates = live;
    for alternative in &mut filtered.alternatives {
        alternative.candidates.retain(|id| live_ids.contains(id));
    }
    Some(filtered)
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

pub fn choices_blockers(ctx: &BlockersContext) -> GameActionChoices {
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
    let constraint = match (ctx.same_color, ctx.distinct_colors) {
        (true, _) => ColorConstraint::SameColor,
        (false, true) => ColorConstraint::DistinctColors,
        (false, false) => ColorConstraint::Any,
    };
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
        constraint,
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
            .map(|(index, (counter, count))| {
                let label = counter.description().into_owned();
                CounterOptionView {
                    index,
                    name: label.clone(),
                    description: label,
                    available: *count,
                }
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

pub fn choices_proliferate(ctx: &ProliferateContext) -> GameActionChoices {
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
        warnings: ctx.plan.warnings.iter().map(mana_payment_warning_label).collect(),
    }
}

fn mana_payment_warning_label(warning: &ironsmith::mana_payment::ManaPaymentWarning) -> String {
    use ironsmith::mana_payment::ManaPaymentWarning;
    match warning {
        ManaPaymentWarning::PaysLife(amount) => format!("pays {amount} life"),
        ManaPaymentWarning::UsesNonUndoSafeSource(id) => format!("uses non-undo-safe source {}", id.0),
        ManaPaymentWarning::UsesPreservedSource(id) => format!("uses preserved source {}", id.0),
        ManaPaymentWarning::ProducesExcessMana(amount) => format!("produces {amount} excess mana"),
        ManaPaymentWarning::RequiresManualChoices => "requires manual choices".to_owned(),
    }
}

/// Converts a raw payload for replay paths where the payload was not checked
/// against the pending action's offered choices.
pub fn to_engine_reply(payload: GameActionPayload, ctx: ReplyContext<'_>) -> MtgResult<EngineReply> {
    to_engine_reply_reason(payload, ctx).map_err(MtgError::InvalidAction)
}

/// Typed-reason variant of `to_engine_reply` for engine paths that wrap the
/// failure in a larger error.
pub fn to_engine_reply_reason(payload: GameActionPayload, ctx: ReplyContext<'_>) -> Result<EngineReply, InvalidActionReason> {
    convert_engine_reply(payload, ctx, false)
}

/// Converts a live submission that already passed `PendingGameAction::parse_submission`.
/// The core proof covers offered choices, so this path skips those repeated checks.
pub fn to_engine_reply_accepted(accepted: AcceptedGameAction, ctx: ReplyContext<'_>) -> MtgResult<EngineReply> {
    convert_engine_reply(accepted.into_payload(), ctx, true).map_err(MtgError::InvalidAction)
}

fn convert_engine_reply(
    payload: GameActionPayload,
    ctx: ReplyContext<'_>,
    validated: bool,
) -> Result<EngineReply, InvalidActionReason> {
    match payload {
        GameActionPayload::Priority { action_index } => {
            let priority = ctx.priority.ok_or(InvalidActionReason::MissingPriorityContext)?;
            let action = priority
                .actions
                .get(action_index)
                .cloned()
                .ok_or(InvalidActionReason::PriorityActionOutOfRange(action_index))?;
            Ok(EngineReply::Priority(action))
        }
        GameActionPayload::PassUntil(until) => {
            if ctx.priority.is_none() {
                return Err(InvalidActionReason::MissingPassUntilContext);
            }
            Ok(EngineReply::PassUntil(until))
        }
        GameActionPayload::Boolean(value) => Ok(EngineReply::Boolean(value)),
        GameActionPayload::Number(value) => Ok(EngineReply::Number(value)),
        GameActionPayload::Text(value) => Ok(EngineReply::Text(value)),
        GameActionPayload::Objects(ids) => Ok(EngineReply::Objects(ids.into_iter().map(object_id).collect())),
        GameActionPayload::Options(options) => Ok(EngineReply::Options(options)),
        GameActionPayload::Targets(targets) => Ok(EngineReply::Targets(
            targets.into_iter().map(target).collect::<Result<Vec<_>, _>>()?,
        )),
        GameActionPayload::Attackers(attackers) => Ok(EngineReply::Attackers(
            attackers
                .into_iter()
                .map(
                    |AttackerInput {
                         creature,
                         target: target_input,
                     }| {
                        Ok(AttackerDeclaration {
                            creature: object_id(creature),
                            target: attack_target(target_input)?,
                        })
                    },
                )
                .collect::<Result<Vec<_>, _>>()?,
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
                     }| Ok((target(target_input)?, amount)),
                )
                .collect::<Result<Vec<_>, _>>()?,
        )),
        GameActionPayload::Colors(colors) => {
            let mut converted = Vec::with_capacity(colors.len());
            for name in colors {
                let normalized = name.to_ascii_lowercase();
                let color =
                    Color::from_mana_code_or_name(&normalized).ok_or_else(|| InvalidActionReason::UnknownColor(name.clone()))?;
                converted.push(color);
            }
            Ok(EngineReply::Colors(converted))
        }
        GameActionPayload::Counters(allocations) => {
            let counters = ctx.counters.ok_or(InvalidActionReason::MissingCountersContext)?;
            let mut converted = Vec::with_capacity(allocations.len());
            for CounterAllocationInput { index, count } in allocations {
                let (counter, _) = counters
                    .available_counters
                    .get(index)
                    .ok_or(InvalidActionReason::CounterIndexOutOfRange(index))?;
                converted.push((*counter, count));
            }
            Ok(EngineReply::Counters(converted))
        }
        GameActionPayload::Partition(ids) => Ok(EngineReply::Partition(ids.into_iter().map(object_id).collect())),
        GameActionPayload::Proliferate(ProliferateInput { permanents, players }) => {
            Ok(EngineReply::Proliferate(ProliferateResponse {
                permanents: permanents.into_iter().map(object_id).collect(),
                players: players.into_iter().map(player_id).collect::<Result<Vec<_>, _>>()?,
            }))
        }
        GameActionPayload::ManaPayment(ManaPaymentInput {
            action,
            source,
            ability_index,
        }) => {
            let mana = ctx.mana_payment.ok_or(InvalidActionReason::MissingManaPaymentContext)?;
            let response = match action {
                ManaPaymentAction::Confirm => {
                    if !validated && !mana.plan.payable {
                        return Err(InvalidActionReason::ManaPaymentNotPayable);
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
                    _ => return Err(InvalidActionReason::MissingManaActivation),
                },
                ManaPaymentAction::Auto => auto_mana_payment_response(&mana.plan),
            };
            Ok(EngineReply::ManaPayment(response))
        }
    }
}

pub fn is_pass_priority(action: &LegalAction) -> bool {
    match action {
        LegalAction::PassPriority => true,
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
        | LegalAction::ShortcutLoop => false,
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

fn player_id(seat: SeatId) -> Result<PlayerId, InvalidActionReason> {
    let index = u8::try_from(seat.index()).map_err(|_| InvalidActionReason::SeatOutOfRange(seat.index()))?;
    Ok(PlayerId::from_index(index))
}

fn target(input: TargetInput) -> Result<Target, InvalidActionReason> {
    Ok(match input {
        TargetInput::Player { seat } => Target::Player(player_id(seat)?),
        TargetInput::Object { object_id: id } => Target::Object(object_id(id)),
    })
}

fn attack_target(input: AttackTargetInput) -> Result<AttackTarget, InvalidActionReason> {
    Ok(match input {
        AttackTargetInput::Player { seat } => AttackTarget::Player(player_id(seat)?),
        AttackTargetInput::Planeswalker { object_id: id } => AttackTarget::Planeswalker(object_id(id)),
        AttackTargetInput::Battle { object_id: id } => AttackTarget::Battle(object_id(id)),
    })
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

#[cfg(test)]
mod tests {
    use agent_knights_core::ProliferateInput as CoreProliferateInput;
    use ironsmith::decisions::context::{DistributeTarget, SelectableObject, SelectableOption, TargetRequirementContext};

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

        let reply = to_engine_reply(
            GameActionPayload::PassUntil(PassUntil::TurnEnd),
            ReplyContext {
                priority: Some(&priority),
                ..ReplyContext::default()
            },
        )
        .unwrap();
        match reply {
            EngineReply::PassUntil(PassUntil::TurnEnd) => {}
            other => panic!("unexpected reply: {other:?}"),
        }

        let reply = to_engine_reply(GameActionPayload::Options(vec![2, 3]), ReplyContext::default()).unwrap();
        match reply {
            EngineReply::Options(options) => assert_eq!(options, vec![2, 3]),
            other => panic!("unexpected reply: {other:?}"),
        }
    }

    #[test]
    fn auto_resolves_single_answer_decisions() {
        let player = PlayerId::from_index(0);

        let mut boolean = BooleanContext::new(player, None, "Pay ward?");
        assert!(auto_boolean_choice(&boolean).is_none());
        boolean.can_accept = false;
        assert_eq!(auto_boolean_choice(&boolean), Some(false));

        assert_eq!(
            auto_number_choice(&NumberContext::new(player, None, 2, 2, "Choose a number")),
            Some(2)
        );
        assert!(auto_number_choice(&NumberContext::new(player, None, 1, 2, "Choose X")).is_none());

        let mut text = TextInputContext::new(player, None, "Name a card");
        text.require_known_value = true;
        text.allowed_names = Some(vec!["Sol Ring".to_owned(), "Forest".to_owned()]);
        assert!(auto_text_choice(&text).is_none());
        text.allowed_names = Some(vec!["Sol Ring".to_owned()]);
        assert_eq!(auto_text_choice(&text), Some("Sol Ring".to_owned()));
        text.excluded_names = vec!["Sol Ring".to_owned()];
        assert!(auto_text_choice(&text).is_none());

        let single_object = SelectObjectsContext::new(
            player,
            None,
            "Discard",
            vec![SelectableObject::new(ObjectId::from_raw(7), "Forest")],
            1,
            Some(1),
        );
        assert_eq!(auto_objects_choice(&single_object), Some(vec![ObjectId::from_raw(7)]));
        let optional_object = SelectObjectsContext::new(
            player,
            None,
            "Discard",
            vec![SelectableObject::new(ObjectId::from_raw(7), "Forest")],
            0,
            Some(1),
        );
        assert!(auto_objects_choice(&optional_object).is_none());

        let single_option = SelectOptionsContext::new(
            player,
            None,
            "Choose a mode",
            vec![SelectableOption::new(1, "Mode one")],
            1,
            1,
        );
        assert_eq!(auto_options_choice(&single_option), Some(vec![1]));
        let optional_option = SelectOptionsContext::new(
            player,
            None,
            "Choose a mode",
            vec![SelectableOption::new(1, "Mode one")],
            0,
            1,
        );
        assert!(auto_options_choice(&optional_option).is_none());

        let no_items = OrderContext::new(player, None, "Order", Vec::new());
        assert_eq!(auto_order_choice(&no_items), Some(Vec::new()));
        let two_items = OrderContext::new(
            player,
            None,
            "Order",
            vec![
                (ObjectId::from_raw(1), "A".to_owned()),
                (ObjectId::from_raw(2), "B".to_owned()),
            ],
        );
        assert!(auto_order_choice(&two_items).is_none());

        let single_target = TargetsContext::new(
            player,
            ObjectId::from_raw(1),
            "Target",
            vec![TargetRequirementContext::single(
                "Pick a player",
                vec![Target::Player(PlayerId::from_index(1))],
            )],
        );
        assert_eq!(
            auto_targets_choice(&single_target),
            Some(vec![Target::Player(PlayerId::from_index(1))])
        );

        let one_target = DistributeContext::new(
            player,
            None,
            "Distribute",
            3,
            vec![DistributeTarget {
                target: Target::Player(PlayerId::from_index(1)),
                name: "Bob".to_owned(),
            }],
            1,
        );
        assert_eq!(
            auto_distribution_choice(&one_target),
            Some(vec![(Target::Player(PlayerId::from_index(1)), 3)])
        );
        let two_targets_min = DistributeContext::new(
            player,
            None,
            "Distribute",
            2,
            vec![
                DistributeTarget {
                    target: Target::Player(PlayerId::from_index(1)),
                    name: "Bob".to_owned(),
                },
                DistributeTarget {
                    target: Target::Player(PlayerId::from_index(0)),
                    name: "Alice".to_owned(),
                },
            ],
            1,
        );
        assert_eq!(
            auto_distribution_choice(&two_targets_min).map(|entries| entries.len()),
            Some(2)
        );

        let empty_counters = CountersContext::new(player, None, Target::Player(player), "Alice", 0, 5, Vec::new());
        assert_eq!(auto_counters_choice(&empty_counters), Some(Vec::new()));
        let forced_counters = CountersContext::new(
            player,
            None,
            Target::Player(player),
            "Alice",
            2,
            2,
            vec![(CounterType::PlusOnePlusOne, 2)],
        );
        assert_eq!(
            auto_counters_choice(&forced_counters),
            Some(vec![(CounterType::PlusOnePlusOne, 2)])
        );

        let empty_partition = PartitionContext::scry(player, None, Vec::new());
        assert_eq!(auto_partition_choice(&empty_partition), Some(Vec::new()));
        let one_card_partition = PartitionContext::scry(player, None, vec![(ObjectId::from_raw(1), "Forest".to_owned())]);
        assert!(auto_partition_choice(&one_card_partition).is_none());

        let empty_proliferate = ProliferateContext::new(player, None, Vec::new(), Vec::new());
        assert!(auto_proliferate_choice(&empty_proliferate).is_some());
        let one_proliferate =
            ProliferateContext::new(player, None, vec![(ObjectId::from_raw(1), "Forest".to_owned())], Vec::new());
        assert!(auto_proliferate_choice(&one_proliferate).is_none());
    }

    #[test]
    fn rejects_wrong_context_and_invalid_values() {
        assert!(to_engine_reply(GameActionPayload::PassUntil(PassUntil::TurnEnd), ReplyContext::default()).is_err());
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
