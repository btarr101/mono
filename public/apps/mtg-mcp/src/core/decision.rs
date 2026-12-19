use std::collections::{BTreeSet, HashSet};

use anyhow::{Result, bail};
use ironsmith::{
    ObjectId, PlayerId,
    combat_state::AttackTarget,
    decision::LegalAction,
    decisions::{
        context::{
            AttackersContext, BlockersContext, BooleanContext, ColorsContext, CountersContext, DistributeContext,
            ManaPaymentContext, NumberContext, OrderContext, PartitionContext, PriorityContext, ProliferateContext,
            SelectObjectsContext, SelectOptionsContext, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    game_state::{GameState, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::view::{AttackTargetView, TargetView, player_name, target_view};

#[derive(Clone, Debug, Serialize)]
pub struct PendingDecisionView {
    pub request_id: String,
    pub player: usize,
    pub player_name: String,
    #[serde(flatten)]
    pub decision: DecisionView,
}

#[derive(Clone, Debug, Serialize)]
pub struct PendingDecisionSummary {
    pub request_id: String,
    pub player: usize,
    pub player_name: String,
    pub kind: String,
    pub prompt: Option<String>,
}

impl PendingDecisionView {
    pub fn summary(&self) -> PendingDecisionSummary {
        PendingDecisionSummary {
            request_id: self.request_id.clone(),
            player: self.player,
            player_name: self.player_name.clone(),
            kind: self.decision.kind().to_string(),
            prompt: self.decision.prompt().map(str::to_string),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecisionView {
    Priority {
        actions: Vec<PriorityActionView>,
    },
    Boolean {
        description: String,
        can_accept: bool,
        source: Option<String>,
        source_name: Option<String>,
    },
    Number {
        description: String,
        min: u32,
        max: u32,
        is_x_value: bool,
        source: Option<String>,
    },
    TextInput {
        description: String,
        placeholder: Option<String>,
        initial_value: Option<String>,
        require_known_value: bool,
        allowed_names: Option<Vec<String>>,
        source: Option<String>,
    },
    SelectObjects {
        description: String,
        source: Option<String>,
        candidates: Vec<SelectableObjectView>,
        min: usize,
        max: Option<usize>,
        allow_partial_completion: bool,
    },
    SelectOptions {
        description: String,
        source: Option<String>,
        options: Vec<OptionView>,
        min: usize,
        max: usize,
    },
    Order {
        description: String,
        source: Option<String>,
        items: Vec<ObjectOptionView>,
        private: bool,
    },
    Attackers {
        options: Vec<AttackerOptionView>,
    },
    Blockers {
        options: Vec<BlockerOptionView>,
    },
    Distribute {
        description: String,
        source: Option<String>,
        total: u32,
        min_per_target: u32,
        targets: Vec<DistributeTargetView>,
    },
    Colors {
        description: String,
        source: Option<String>,
        count: u32,
        same_color: bool,
        distinct_colors: bool,
        available_colors: Vec<String>,
    },
    Counters {
        target: TargetView,
        target_name: String,
        min_total: u64,
        max_total: u64,
        available: Vec<CounterOptionView>,
        source: Option<String>,
    },
    Partition {
        description: String,
        source: Option<String>,
        cards: Vec<ObjectOptionView>,
        primary_label: String,
        secondary_label: String,
    },
    Proliferate {
        permanents: Vec<ObjectOptionView>,
        players: Vec<PlayerOptionView>,
    },
    Targets {
        context: String,
        source: Option<String>,
        requirements: Vec<TargetRequirementView>,
    },
    ManaPayment {
        subject: String,
        source: Option<String>,
        payable: bool,
        plan_id: u64,
        request_hash: u64,
        life_to_pay: u32,
        mana_ability_steps: Vec<ManaActivationView>,
        warnings: Vec<String>,
    },
}

impl DecisionView {
    pub fn kind(&self) -> &'static str {
        match self {
            DecisionView::Priority { .. } => "priority",
            DecisionView::Boolean { .. } => "boolean",
            DecisionView::Number { .. } => "number",
            DecisionView::TextInput { .. } => "text_input",
            DecisionView::SelectObjects { .. } => "select_objects",
            DecisionView::SelectOptions { .. } => "select_options",
            DecisionView::Order { .. } => "order",
            DecisionView::Attackers { .. } => "attackers",
            DecisionView::Blockers { .. } => "blockers",
            DecisionView::Distribute { .. } => "distribute",
            DecisionView::Colors { .. } => "colors",
            DecisionView::Counters { .. } => "counters",
            DecisionView::Partition { .. } => "partition",
            DecisionView::Proliferate { .. } => "proliferate",
            DecisionView::Targets { .. } => "targets",
            DecisionView::ManaPayment { .. } => "mana_payment",
        }
    }

    pub fn prompt(&self) -> Option<&str> {
        match self {
            DecisionView::Priority { .. } => None,
            DecisionView::Boolean { description, .. }
            | DecisionView::Number { description, .. }
            | DecisionView::TextInput { description, .. }
            | DecisionView::SelectObjects { description, .. }
            | DecisionView::SelectOptions { description, .. }
            | DecisionView::Order { description, .. }
            | DecisionView::Distribute { description, .. }
            | DecisionView::Colors { description, .. }
            | DecisionView::Partition { description, .. } => Some(description),
            DecisionView::Attackers { .. } => Some("Declare attackers"),
            DecisionView::Blockers { .. } => Some("Declare blockers"),
            DecisionView::Counters { target_name, .. } => Some(target_name),
            DecisionView::Proliferate { .. } => Some("Choose permanents and players to proliferate"),
            DecisionView::Targets { context, .. } => Some(context),
            DecisionView::ManaPayment { subject, .. } => Some(subject),
        }
    }
}

impl DecisionView {
    pub fn priority(_game: &GameState, ctx: &PriorityContext) -> Self {
        let actions = ctx
            .actions
            .iter_with_labels()
            .enumerate()
            .map(|(index, (action, label))| PriorityActionView {
                index,
                kind: legal_action_kind(action).to_string(),
                label: label.to_string(),
            })
            .collect();
        DecisionView::Priority { actions }
    }

    pub fn boolean(game: &GameState, ctx: &BooleanContext) -> Self {
        DecisionView::Boolean {
            description: ctx.description.clone(),
            can_accept: ctx.can_accept,
            source: ctx.source.map(|id| id.0.to_string()),
            source_name: ctx
                .source_name
                .clone()
                .or_else(|| ctx.source.and_then(|id| object_name(game, id))),
        }
    }

    pub fn number(game: &GameState, ctx: &NumberContext) -> Self {
        DecisionView::Number {
            description: ctx.description.clone(),
            min: ctx.min,
            max: ctx.max,
            is_x_value: ctx.is_x_value,
            source: ctx.source.and_then(|id| object_name(game, id)),
        }
    }

    pub fn text_input(game: &GameState, ctx: &TextInputContext) -> Self {
        DecisionView::TextInput {
            description: ctx.description.clone(),
            placeholder: ctx.placeholder.clone(),
            initial_value: ctx.initial_value.clone(),
            require_known_value: ctx.require_known_value,
            allowed_names: ctx.allowed_names.clone(),
            source: ctx.source.and_then(|id| object_name(game, id)),
        }
    }

    pub fn select_objects(game: &GameState, ctx: &SelectObjectsContext) -> Self {
        DecisionView::SelectObjects {
            description: ctx.description.clone(),
            source: ctx.source.and_then(|id| object_name(game, id)),
            candidates: ctx
                .candidates
                .iter()
                .map(|candidate| SelectableObjectView {
                    id: candidate.id.0,
                    name: candidate.name.clone(),
                    legal: candidate.legal,
                })
                .collect(),
            min: ctx.min,
            max: ctx.max,
            allow_partial_completion: ctx.allow_partial_completion,
        }
    }

    pub fn select_options(game: &GameState, ctx: &SelectOptionsContext) -> Self {
        DecisionView::SelectOptions {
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

    pub fn order(game: &GameState, ctx: &OrderContext) -> Self {
        DecisionView::Order {
            description: ctx.description.clone(),
            source: ctx.source.and_then(|id| object_name(game, id)),
            items: ctx
                .items
                .iter()
                .map(|(id, name)| ObjectOptionView {
                    id: id.0,
                    name: name.clone(),
                })
                .collect(),
            private: ctx.private,
        }
    }

    pub fn attackers(game: &GameState, ctx: &AttackersContext) -> Self {
        let options = ctx
            .attacker_options
            .iter()
            .map(|option| AttackerOptionView {
                creature: ObjectOptionView {
                    id: option.creature.0,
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
        DecisionView::Attackers { options }
    }

    pub fn blockers(_game: &GameState, ctx: &BlockersContext) -> Self {
        let options = ctx
            .blocker_options
            .iter()
            .map(|option| BlockerOptionView {
                attacker: ObjectOptionView {
                    id: option.attacker.0,
                    name: option.attacker_name.clone(),
                },
                valid_blockers: option
                    .valid_blockers
                    .iter()
                    .map(|(id, name)| ObjectOptionView {
                        id: id.0,
                        name: name.clone(),
                    })
                    .collect(),
                min_blockers: option.min_blockers,
            })
            .collect();
        DecisionView::Blockers { options }
    }

    pub fn distribute(game: &GameState, ctx: &DistributeContext) -> Self {
        DecisionView::Distribute {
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

    pub fn colors(game: &GameState, ctx: &ColorsContext) -> Self {
        let available_colors = ctx
            .available_colors
            .clone()
            .unwrap_or_else(|| ironsmith::color::Color::ALL.to_vec())
            .into_iter()
            .map(|color| color.name().to_string())
            .collect();
        DecisionView::Colors {
            description: ctx.description.clone(),
            source: ctx.source.and_then(|id| object_name(game, id)),
            count: ctx.count,
            same_color: ctx.same_color,
            distinct_colors: ctx.distinct_colors,
            available_colors,
        }
    }

    pub fn counters(game: &GameState, ctx: &CountersContext) -> Self {
        DecisionView::Counters {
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

    pub fn partition(game: &GameState, ctx: &PartitionContext) -> Self {
        DecisionView::Partition {
            description: ctx.description.clone(),
            source: ctx.source.and_then(|id| object_name(game, id)),
            cards: ctx
                .cards
                .iter()
                .map(|(id, name)| ObjectOptionView {
                    id: id.0,
                    name: name.clone(),
                })
                .collect(),
            primary_label: ctx.primary_label.clone(),
            secondary_label: ctx.secondary_label.clone(),
        }
    }

    pub fn proliferate(_game: &GameState, ctx: &ProliferateContext) -> Self {
        DecisionView::Proliferate {
            permanents: ctx
                .eligible_permanents
                .iter()
                .map(|(id, name)| ObjectOptionView {
                    id: id.0,
                    name: name.clone(),
                })
                .collect(),
            players: ctx
                .eligible_players
                .iter()
                .map(|(player, name)| PlayerOptionView {
                    seat: player.index(),
                    name: name.clone(),
                })
                .collect(),
        }
    }

    pub fn targets(game: &GameState, ctx: &TargetsContext) -> Self {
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
        DecisionView::Targets {
            context: ctx.context.clone(),
            source: object_name(game, ctx.source),
            requirements,
        }
    }

    pub fn mana_payment(game: &GameState, ctx: &ManaPaymentContext) -> Self {
        DecisionView::ManaPayment {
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
                    source: step.source.0,
                    source_name: object_name(game, step.source),
                    ability_index: step.ability_index,
                })
                .collect(),
            warnings: ctx.plan.warnings.iter().map(|warning| format!("{warning:?}")).collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PriorityActionView {
    pub index: usize,
    pub kind: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SelectableObjectView {
    pub id: u64,
    pub name: String,
    pub legal: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ObjectOptionView {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct OptionView {
    pub index: usize,
    pub description: String,
    pub legal: bool,
    pub point_cost: u32,
    pub repeatable: bool,
    pub max_count: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttackerOptionView {
    pub creature: ObjectOptionView,
    pub valid_targets: Vec<AttackTargetView>,
    pub must_attack: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlockerOptionView {
    pub attacker: ObjectOptionView,
    pub valid_blockers: Vec<ObjectOptionView>,
    pub min_blockers: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct DistributeTargetView {
    pub target: TargetView,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CounterOptionView {
    pub index: usize,
    pub name: String,
    pub description: String,
    pub available: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerOptionView {
    pub seat: usize,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TargetRequirementView {
    pub description: String,
    pub min_targets: usize,
    pub max_targets: Option<usize>,
    pub legal_targets: Vec<TargetView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub legal_target_sets: Vec<Vec<TargetView>>,
    pub additional_target_budget: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManaActivationView {
    pub source: u64,
    pub source_name: Option<String>,
    pub ability_index: usize,
}

fn object_name(game: &GameState, id: ObjectId) -> Option<String> { game.object(id).map(|object| object.name.to_string()) }

fn attack_target_view(game: &GameState, target: &AttackTarget) -> Option<AttackTargetView> {
    match target {
        AttackTarget::Player(player) => Some(AttackTargetView {
            kind: "player".to_string(),
            id: player.index() as u64,
            name: player_name(game, *player),
        }),
        AttackTarget::Planeswalker(id) => Some(AttackTargetView {
            kind: "planeswalker".to_string(),
            id: id.0,
            name: object_name(game, *id).unwrap_or_else(|| "planeswalker".to_string()),
        }),
        AttackTarget::Battle(id) => Some(AttackTargetView {
            kind: "battle".to_string(),
            id: id.0,
            name: object_name(game, *id).unwrap_or_else(|| "battle".to_string()),
        }),
        AttackTarget::Nothing { .. } => None,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum DecisionReply {
    Boolean(bool),
    Number(u32),
    Text(String),
    Objects(Vec<u64>),
    Options(Vec<usize>),
    Targets(Vec<TargetInput>),
    Attackers(Vec<AttackerInput>),
    Blockers(Vec<BlockerInput>),
    Distribution(Vec<DistributionInput>),
    Colors(Vec<String>),
    Counters(Vec<CounterAllocationInput>),
    Partition(Vec<u64>),
    Proliferate(ProliferateInput),
    Priority(usize),
    ManaPayment(ManaPaymentInput),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetInput {
    Player { seat: usize },
    Object { id: u64 },
}

impl TargetInput {
    pub fn into_target(self) -> Target {
        match self {
            TargetInput::Player { seat } => Target::Player(PlayerId::from_index(seat as u8)),
            TargetInput::Object { id } => Target::Object(ObjectId::from_raw(id)),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttackTargetInput {
    Player { seat: usize },
    Planeswalker { id: u64 },
    Battle { id: u64 },
}

impl AttackTargetInput {
    pub fn into_attack_target(self) -> AttackTarget {
        match self {
            AttackTargetInput::Player { seat } => AttackTarget::Player(PlayerId::from_index(seat as u8)),
            AttackTargetInput::Planeswalker { id } => AttackTarget::Planeswalker(ObjectId::from_raw(id)),
            AttackTargetInput::Battle { id } => AttackTarget::Battle(ObjectId::from_raw(id)),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttackerInput {
    pub creature: u64,
    pub target: AttackTargetInput,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlockerInput {
    pub blocker: u64,
    pub attacker: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistributionInput {
    pub target: TargetInput,
    pub amount: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProliferateInput {
    pub permanents: Vec<u64>,
    pub players: Vec<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CounterAllocationInput {
    pub index: usize,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManaPaymentInput {
    pub action: ManaPaymentAction,
    pub source: Option<u64>,
    pub ability_index: Option<usize>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManaPaymentAction {
    Confirm,
    Cancel,
    Activate,
}

#[derive(Deserialize)]
struct BooleanResponse {
    value: bool,
}

#[derive(Deserialize)]
struct NumberResponse {
    value: u32,
}

#[derive(Deserialize)]
struct TextResponse {
    value: String,
}

#[derive(Deserialize)]
struct ObjectsResponse {
    objects: Vec<u64>,
}

#[derive(Deserialize)]
struct OptionsResponse {
    options: Vec<usize>,
}

#[derive(Deserialize)]
struct TargetsResponse {
    targets: Vec<TargetInput>,
}

#[derive(Deserialize)]
struct AttackersResponse {
    attackers: Vec<AttackerInput>,
}

#[derive(Deserialize)]
struct BlockersResponse {
    blockers: Vec<BlockerInput>,
}

#[derive(Deserialize)]
struct DistributionResponse {
    distribution: Vec<DistributionInput>,
}

#[derive(Deserialize)]
struct ColorsResponse {
    colors: Vec<String>,
}

#[derive(Deserialize)]
struct CountersResponse {
    allocations: Vec<CounterAllocationInput>,
}

pub fn parse_decision_response(view: &DecisionView, response: &Value) -> Result<DecisionReply> {
    match view {
        DecisionView::Priority { .. } => bail!("priority decisions use take_action or pass_priority"),
        DecisionView::Boolean { can_accept, .. } => {
            let response: BooleanResponse = serde_json::from_value(response.clone())?;
            if response.value && !can_accept {
                bail!("this choice cannot be accepted");
            }
            Ok(DecisionReply::Boolean(response.value))
        }
        DecisionView::Number { min, max, .. } => {
            let response: NumberResponse = serde_json::from_value(response.clone())?;
            if response.value < *min || response.value > *max {
                bail!("number {} is outside {}..={}", response.value, min, max);
            }
            Ok(DecisionReply::Number(response.value))
        }
        DecisionView::TextInput {
            require_known_value,
            allowed_names,
            ..
        } => {
            let response: TextResponse = serde_json::from_value(response.clone())?;
            let value = response.value.trim();
            if value.is_empty() {
                bail!("text choice cannot be empty");
            }
            if *require_known_value {
                if let Some(allowed) = allowed_names {
                    if !allowed.iter().any(|name| name.eq_ignore_ascii_case(value)) {
                        bail!("text choice is not an allowed card name");
                    }
                } else if value.trim().is_empty() {
                    bail!("text choice cannot be empty");
                }
            }
            Ok(DecisionReply::Text(value.to_string()))
        }
        DecisionView::SelectObjects {
            candidates,
            min,
            max,
            allow_partial_completion,
            ..
        } => {
            let response: ObjectsResponse = serde_json::from_value(response.clone())?;
            validate_unique("objects", &response.objects)?;
            let legal: HashSet<u64> = candidates
                .iter()
                .filter(|candidate| candidate.legal)
                .map(|candidate| candidate.id)
                .collect();
            for id in &response.objects {
                if !legal.contains(id) {
                    bail!("object {id} is not a legal candidate");
                }
            }
            let min = if *allow_partial_completion { 0 } else { *min };
            if response.objects.len() < min {
                bail!("select at least {min} objects");
            }
            if let Some(max) = max {
                if response.objects.len() > *max {
                    bail!("select at most {max} objects");
                }
            }
            Ok(DecisionReply::Objects(response.objects))
        }
        DecisionView::SelectOptions { options, min, max, .. } => {
            let response: OptionsResponse = serde_json::from_value(response.clone())?;
            let mut total = 0usize;
            let mut counts = std::collections::HashMap::new();
            for index in &response.options {
                let option = options
                    .iter()
                    .find(|option| option.index == *index)
                    .ok_or_else(|| anyhow::anyhow!("unknown option index {index}"))?;
                if !option.legal {
                    bail!("option {index} is not legal");
                }
                let count = counts.entry(*index).or_insert(0usize);
                *count += 1;
                let limit = if option.repeatable {
                    option.max_count.unwrap_or(u32::MAX) as usize
                } else {
                    1
                };
                if *count > limit {
                    bail!("option {index} was selected too many times");
                }
                total += option.point_cost.max(1) as usize;
            }
            if total < *min || total > *max {
                bail!("option point total {total} is outside {min}..={max}");
            }
            Ok(DecisionReply::Options(response.options))
        }
        DecisionView::Order { items, .. } => {
            let response: ObjectsResponse = serde_json::from_value(response.clone())?;
            let expected: BTreeSet<u64> = items.iter().map(|item| item.id).collect();
            let provided: BTreeSet<u64> = response.objects.iter().copied().collect();
            if expected.len() != response.objects.len() || expected != provided {
                bail!("order must contain every listed item exactly once");
            }
            Ok(DecisionReply::Objects(response.objects))
        }
        DecisionView::Attackers { options } => {
            let response: AttackersResponse = serde_json::from_value(response.clone())?;
            let mut creatures = HashSet::new();
            for attacker in &response.attackers {
                if !creatures.insert(attacker.creature) {
                    bail!("creature {} declared as attacker more than once", attacker.creature);
                }
                let option = options
                    .iter()
                    .find(|option| option.creature.id == attacker.creature)
                    .ok_or_else(|| anyhow::anyhow!("creature {} cannot attack", attacker.creature))?;
                let target = attack_target_key(&attacker.target);
                let matches = option
                    .valid_targets
                    .iter()
                    .any(|valid| attack_target_view_key(valid) == target);
                if !matches {
                    bail!("invalid attack target for creature {}", attacker.creature);
                }
            }
            for option in options {
                if option.must_attack && !creatures.contains(&option.creature.id) {
                    bail!("creature {} must attack", option.creature.id);
                }
            }
            Ok(DecisionReply::Attackers(response.attackers))
        }
        DecisionView::Blockers { options } => {
            let response: BlockersResponse = serde_json::from_value(response.clone())?;
            let mut blockers = HashSet::new();
            for blocker in &response.blockers {
                if !blockers.insert(blocker.blocker) {
                    bail!("creature {} declared as blocker more than once", blocker.blocker);
                }
                let option = options
                    .iter()
                    .find(|option| option.attacker.id == blocker.attacker)
                    .ok_or_else(|| anyhow::anyhow!("attacker {} is not being blocked", blocker.attacker))?;
                if !option.valid_blockers.iter().any(|valid| valid.id == blocker.blocker) {
                    bail!("creature {} cannot block {}", blocker.blocker, blocker.attacker);
                }
            }
            for option in options {
                let count = response
                    .blockers
                    .iter()
                    .filter(|blocker| blocker.attacker == option.attacker.id)
                    .count();
                if count > 0 && count < option.min_blockers {
                    bail!(
                        "attacker {} requires at least {} blockers",
                        option.attacker.id,
                        option.min_blockers
                    );
                }
            }
            Ok(DecisionReply::Blockers(response.blockers))
        }
        DecisionView::Distribute {
            targets,
            total,
            min_per_target,
            ..
        } => {
            let response: DistributionResponse = serde_json::from_value(response.clone())?;
            let mut seen = HashSet::new();
            let mut sum = 0u32;
            for allocation in &response.distribution {
                if allocation.amount == 0 {
                    continue;
                }
                let key = target_input_key(&allocation.target);
                if !seen.insert(key.clone()) {
                    bail!("target listed more than once in distribution");
                }
                let valid = targets.iter().any(|target| target_view_key(&target.target) == key);
                if !valid {
                    bail!("target is not legal for this distribution");
                }
                if allocation.amount < *min_per_target {
                    bail!("each target must receive at least {min_per_target}");
                }
                sum = sum.saturating_add(allocation.amount);
            }
            if sum != *total {
                bail!("distribution must assign exactly {total} total, got {sum}");
            }
            Ok(DecisionReply::Distribution(response.distribution))
        }
        DecisionView::Colors {
            count,
            same_color,
            distinct_colors,
            available_colors,
            ..
        } => {
            let response: ColorsResponse = serde_json::from_value(response.clone())?;
            let mut names = Vec::with_capacity(response.colors.len());
            for raw in &response.colors {
                let color = ironsmith::color::Color::from_mana_code_or_name(&raw.to_ascii_lowercase())
                    .ok_or_else(|| anyhow::anyhow!("unknown color: {raw}"))?;
                let name = color.name().to_string();
                if !available_colors.iter().any(|available| available == &name) {
                    bail!("color {name} is not available");
                }
                names.push(name);
            }
            if names.len() != *count as usize {
                bail!("expected {count} color selections, got {}", names.len());
            }
            if *same_color && names.iter().any(|name| name != &names[0]) {
                bail!("all selected colors must be the same");
            }
            if *distinct_colors
                && available_colors.len() >= *count as usize
                && names.iter().collect::<HashSet<_>>().len() != names.len()
            {
                bail!("selected colors must be distinct");
            }
            Ok(DecisionReply::Colors(names))
        }
        DecisionView::Counters {
            available,
            min_total,
            max_total,
            ..
        } => {
            let response: CountersResponse = serde_json::from_value(response.clone())?;
            let mut seen = HashSet::new();
            let mut total = 0u64;
            for allocation in &response.allocations {
                if !seen.insert(allocation.index) {
                    bail!("counter index {} listed more than once", allocation.index);
                }
                let option = available
                    .iter()
                    .find(|option| option.index == allocation.index)
                    .ok_or_else(|| anyhow::anyhow!("unknown counter index {}", allocation.index))?;
                if allocation.count == 0 || allocation.count > option.available {
                    bail!(
                        "counter allocation for index {} must be between 1 and {}",
                        allocation.index,
                        option.available
                    );
                }
                total += allocation.count as u64;
            }
            if total < *min_total || total > *max_total {
                bail!("total counters removed {total} is outside {min_total}..={max_total}");
            }
            Ok(DecisionReply::Counters(response.allocations))
        }
        DecisionView::Partition { cards, .. } => {
            let response: ObjectsResponse = serde_json::from_value(response.clone())?;
            validate_unique("objects", &response.objects)?;
            let valid: HashSet<u64> = cards.iter().map(|card| card.id).collect();
            for id in &response.objects {
                if !valid.contains(id) {
                    bail!("object {id} is not in this partition");
                }
            }
            Ok(DecisionReply::Partition(response.objects))
        }
        DecisionView::Proliferate { permanents, players } => {
            let response: ProliferateInput = serde_json::from_value(response.clone())?;
            validate_unique("permanents", &response.permanents)?;
            validate_unique("players", &response.players)?;
            let valid_permanents: HashSet<u64> = permanents.iter().map(|permanent| permanent.id).collect();
            let valid_players: HashSet<usize> = players.iter().map(|player| player.seat).collect();
            for id in &response.permanents {
                if !valid_permanents.contains(id) {
                    bail!("permanent {id} cannot be proliferated");
                }
            }
            for seat in &response.players {
                if !valid_players.contains(seat) {
                    bail!("player {seat} cannot be proliferated");
                }
            }
            Ok(DecisionReply::Proliferate(response))
        }
        DecisionView::Targets { requirements, .. } => {
            let response: TargetsResponse = serde_json::from_value(response.clone())?;
            let mut legal = HashSet::new();
            for requirement in requirements {
                for target in &requirement.legal_targets {
                    legal.insert(target_view_key(target));
                }
                for set in &requirement.legal_target_sets {
                    for target in set {
                        legal.insert(target_view_key(target));
                    }
                }
            }
            for target in &response.targets {
                if !legal.contains(&target_input_key(target)) {
                    bail!("target is not legal for this effect");
                }
            }
            let min_total: usize = requirements.iter().map(|requirement| requirement.min_targets).sum();
            let max_total: Option<usize> = requirements
                .iter()
                .try_fold(0usize, |total, requirement| requirement.max_targets.map(|max| total + max));
            if response.targets.len() < min_total {
                bail!("choose at least {min_total} targets");
            }
            if let Some(max_total) = max_total {
                if response.targets.len() > max_total {
                    bail!("choose at most {max_total} targets");
                }
            }
            Ok(DecisionReply::Targets(response.targets))
        }
        DecisionView::ManaPayment { payable, .. } => {
            let response: ManaPaymentInput = serde_json::from_value(response.clone())?;
            match response.action {
                ManaPaymentAction::Confirm => {
                    if !payable {
                        bail!("the current mana plan is not payable");
                    }
                }
                ManaPaymentAction::Cancel => {}
                ManaPaymentAction::Activate => {
                    if response.source.is_none() || response.ability_index.is_none() {
                        bail!("activate requires source and ability_index");
                    }
                }
            }
            Ok(DecisionReply::ManaPayment(response))
        }
    }
}

pub fn decision_reply_to_attackers(reply: DecisionReply) -> Option<Vec<AttackerDeclaration>> {
    match reply {
        DecisionReply::Attackers(attackers) => Some(
            attackers
                .into_iter()
                .map(|attacker| AttackerDeclaration {
                    creature: ObjectId::from_raw(attacker.creature),
                    target: attacker.target.into_attack_target(),
                })
                .collect(),
        ),
        _ => None,
    }
}

pub fn decision_reply_to_blockers(reply: DecisionReply) -> Option<Vec<BlockerDeclaration>> {
    match reply {
        DecisionReply::Blockers(blockers) => Some(
            blockers
                .into_iter()
                .map(|blocker| BlockerDeclaration {
                    blocker: ObjectId::from_raw(blocker.blocker),
                    blocking: ObjectId::from_raw(blocker.attacker),
                })
                .collect(),
        ),
        _ => None,
    }
}

fn validate_unique<T: Eq + std::hash::Hash + std::fmt::Display>(label: &str, values: &[T]) -> Result<()> {
    let mut seen = HashSet::new();
    for value in values {
        if !seen.insert(value) {
            bail!("{label} contains duplicate value {value}");
        }
    }
    Ok(())
}

fn target_view_key(target: &TargetView) -> String { format!("{}:{}", target.kind, target.id) }

fn target_input_key(target: &TargetInput) -> String {
    match target {
        TargetInput::Player { seat } => format!("player:{seat}"),
        TargetInput::Object { id } => format!("object:{id}"),
    }
}

fn attack_target_view_key(target: &AttackTargetView) -> String { format!("{}:{}", target.kind, target.id) }

fn attack_target_key(target: &AttackTargetInput) -> String {
    match target {
        AttackTargetInput::Player { seat } => format!("player:{seat}"),
        AttackTargetInput::Planeswalker { id } => format!("planeswalker:{id}"),
        AttackTargetInput::Battle { id } => format!("battle:{id}"),
    }
}

// Re-export types used by the interactive session conversions.
pub use ironsmith::{color::Color, mana_payment::ManaPaymentResponse, object::CounterType};

pub fn decision_reply_to_targets(reply: DecisionReply) -> Option<Vec<Target>> {
    match reply {
        DecisionReply::Targets(targets) => Some(targets.into_iter().map(TargetInput::into_target).collect()),
        _ => None,
    }
}

pub fn decision_reply_to_distribution(reply: DecisionReply) -> Option<Vec<(Target, u32)>> {
    match reply {
        DecisionReply::Distribution(distribution) => Some(
            distribution
                .into_iter()
                .map(|allocation| (allocation.target.into_target(), allocation.amount))
                .collect(),
        ),
        _ => None,
    }
}

pub fn decision_reply_to_proliferate(reply: DecisionReply) -> Option<ironsmith::decisions::ProliferateResponse> {
    match reply {
        DecisionReply::Proliferate(input) => Some(ironsmith::decisions::ProliferateResponse {
            permanents: input.permanents.into_iter().map(ObjectId::from_raw).collect(),
            players: input
                .players
                .into_iter()
                .map(|seat| PlayerId::from_index(seat as u8))
                .collect(),
        }),
        _ => None,
    }
}
