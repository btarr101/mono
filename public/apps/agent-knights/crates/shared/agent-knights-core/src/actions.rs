use crate::{
    ids::{GameActionId, GameObjectId, SeatId},
    messaging::MessageRoundView,
    metadata::GameOutcome,
    state::{AttackTargetView, TargetView},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameActionKind {
    Priority,
    Boolean,
    Number,
    Text,
    Objects,
    Options,
    Order,
    Attackers,
    Blockers,
    Distribution,
    Colors,
    Counters,
    Partition,
    Proliferate,
    Targets,
    ManaPayment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameActionChoices {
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
    Text {
        description: String,
        placeholder: Option<String>,
        initial_value: Option<String>,
        require_known_value: bool,
        allowed_names: Option<Vec<String>>,
        source: Option<String>,
    },
    Objects {
        description: String,
        source: Option<String>,
        candidates: Vec<SelectableObjectView>,
        min: usize,
        max: Option<usize>,
        allow_partial_completion: bool,
    },
    Options {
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
    Distribution {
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

impl GameActionChoices {
    pub fn kind(&self) -> GameActionKind {
        match self {
            GameActionChoices::Priority { .. } => GameActionKind::Priority,
            GameActionChoices::Boolean { .. } => GameActionKind::Boolean,
            GameActionChoices::Number { .. } => GameActionKind::Number,
            GameActionChoices::Text { .. } => GameActionKind::Text,
            GameActionChoices::Objects { .. } => GameActionKind::Objects,
            GameActionChoices::Options { .. } => GameActionKind::Options,
            GameActionChoices::Order { .. } => GameActionKind::Order,
            GameActionChoices::Attackers { .. } => GameActionKind::Attackers,
            GameActionChoices::Blockers { .. } => GameActionKind::Blockers,
            GameActionChoices::Distribution { .. } => GameActionKind::Distribution,
            GameActionChoices::Colors { .. } => GameActionKind::Colors,
            GameActionChoices::Counters { .. } => GameActionKind::Counters,
            GameActionChoices::Partition { .. } => GameActionKind::Partition,
            GameActionChoices::Proliferate { .. } => GameActionKind::Proliferate,
            GameActionChoices::Targets { .. } => GameActionKind::Targets,
            GameActionChoices::ManaPayment { .. } => GameActionKind::ManaPayment,
        }
    }

    pub fn prompt(&self) -> Option<&str> {
        match self {
            GameActionChoices::Priority { .. } => None,
            GameActionChoices::Boolean { description, .. }
            | GameActionChoices::Number { description, .. }
            | GameActionChoices::Text { description, .. }
            | GameActionChoices::Objects { description, .. }
            | GameActionChoices::Options { description, .. }
            | GameActionChoices::Order { description, .. }
            | GameActionChoices::Distribution { description, .. }
            | GameActionChoices::Colors { description, .. }
            | GameActionChoices::Partition { description, .. } => Some(description),
            GameActionChoices::Attackers { .. } => Some("Declare attackers"),
            GameActionChoices::Blockers { .. } => Some("Declare blockers"),
            GameActionChoices::Counters { target_name, .. } => Some(target_name),
            GameActionChoices::Proliferate { .. } => Some("Choose permanents and players to proliferate"),
            GameActionChoices::Targets { context, .. } => Some(context),
            GameActionChoices::ManaPayment { subject, .. } => Some(subject),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingGameAction {
    pub action_id: GameActionId,
    pub seat: SeatId,
    pub prompt: Option<String>,
    pub choices: GameActionChoices,
}

impl PendingGameAction {
    pub fn new(action_id: GameActionId, seat: SeatId, choices: GameActionChoices) -> Self {
        let prompt = choices.prompt().map(str::to_string);
        Self {
            action_id,
            seat,
            prompt,
            choices,
        }
    }

    pub fn kind(&self) -> GameActionKind { self.choices.kind() }

    /// A submission needs a journal thought unless it is routine plumbing
    /// (mana payment steps or passing priority).
    pub fn submission_is_significant(&self, payload: &GameActionPayload) -> bool {
        match self.kind() {
            GameActionKind::ManaPayment => false,
            GameActionKind::Priority => match payload {
                GameActionPayload::Priority { action_index } => match &self.choices {
                    GameActionChoices::Priority { actions } => actions
                        .get(*action_index)
                        .map(|action| action.kind != "pass_priority")
                        .unwrap_or(true),
                    _ => true,
                },
                _ => true,
            },
            GameActionKind::Boolean
            | GameActionKind::Number
            | GameActionKind::Text
            | GameActionKind::Objects
            | GameActionKind::Options
            | GameActionKind::Order
            | GameActionKind::Attackers
            | GameActionKind::Blockers
            | GameActionKind::Distribution
            | GameActionKind::Colors
            | GameActionKind::Counters
            | GameActionKind::Partition
            | GameActionKind::Proliferate
            | GameActionKind::Targets => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriorityActionView {
    pub index: usize,
    pub kind: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectableObjectView {
    pub object_id: GameObjectId,
    pub name: String,
    pub legal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectOptionView {
    pub object_id: GameObjectId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionView {
    pub index: usize,
    pub description: String,
    pub legal: bool,
    pub point_cost: u32,
    pub repeatable: bool,
    pub max_count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackerOptionView {
    pub creature: ObjectOptionView,
    pub valid_targets: Vec<AttackTargetView>,
    pub must_attack: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockerOptionView {
    pub attacker: ObjectOptionView,
    pub valid_blockers: Vec<ObjectOptionView>,
    pub min_blockers: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistributeTargetView {
    pub target: TargetView,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterOptionView {
    pub index: usize,
    pub name: String,
    pub description: String,
    pub available: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerOptionView {
    pub seat: SeatId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetRequirementView {
    pub description: String,
    pub min_targets: usize,
    pub max_targets: Option<usize>,
    pub legal_targets: Vec<TargetView>,
    pub legal_target_sets: Vec<Vec<TargetView>>,
    pub additional_target_budget: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaActivationView {
    pub source: GameObjectId,
    pub source_name: Option<String>,
    pub ability_index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetInput {
    Player { seat: SeatId },
    Object { object_id: GameObjectId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttackTargetInput {
    Player { seat: SeatId },
    Planeswalker { object_id: GameObjectId },
    Battle { object_id: GameObjectId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackerInput {
    pub creature: GameObjectId,
    pub target: AttackTargetInput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockerInput {
    pub blocker: GameObjectId,
    pub attacker: GameObjectId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistributionInput {
    pub target: TargetInput,
    pub amount: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProliferateInput {
    pub permanents: Vec<GameObjectId>,
    pub players: Vec<SeatId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterAllocationInput {
    pub index: usize,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManaPaymentAction {
    Confirm,
    Cancel,
    Activate,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaPaymentInput {
    pub action: ManaPaymentAction,
    pub source: Option<GameObjectId>,
    pub ability_index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameActionPayload {
    Priority { action_index: usize },
    Boolean(bool),
    Number(u32),
    Text(String),
    Objects(Vec<GameObjectId>),
    Options(Vec<usize>),
    Targets(Vec<TargetInput>),
    Attackers(Vec<AttackerInput>),
    Blockers(Vec<BlockerInput>),
    Distribution(Vec<DistributionInput>),
    Colors(Vec<String>),
    Counters(Vec<CounterAllocationInput>),
    Partition(Vec<GameObjectId>),
    Proliferate(ProliferateInput),
    ManaPayment(ManaPaymentInput),
}

impl GameActionPayload {
    pub fn kind(&self) -> GameActionKind {
        match self {
            GameActionPayload::Priority { .. } => GameActionKind::Priority,
            GameActionPayload::Boolean(_) => GameActionKind::Boolean,
            GameActionPayload::Number(_) => GameActionKind::Number,
            GameActionPayload::Text(_) => GameActionKind::Text,
            // Order decisions also submit an ordered Objects payload.
            GameActionPayload::Objects(_) => GameActionKind::Objects,
            GameActionPayload::Partition(_) => GameActionKind::Partition,
            GameActionPayload::Options(_) => GameActionKind::Options,
            GameActionPayload::Targets(_) => GameActionKind::Targets,
            GameActionPayload::Attackers(_) => GameActionKind::Attackers,
            GameActionPayload::Blockers(_) => GameActionKind::Blockers,
            GameActionPayload::Distribution(_) => GameActionKind::Distribution,
            GameActionPayload::Colors(_) => GameActionKind::Colors,
            GameActionPayload::Counters(_) => GameActionKind::Counters,
            GameActionPayload::Proliferate(_) => GameActionKind::Proliferate,
            GameActionPayload::ManaPayment(_) => GameActionKind::ManaPayment,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameActionsView {
    Pending(PendingGameAction),
    MessagePending(MessageRoundView),
    Waiting,
    Terminal {
        outcome: Option<GameOutcome>,
        error: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionOutcome {
    pub action_id: GameActionId,
    pub seat: SeatId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_action_derives_prompt_and_kind() {
        let priority = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority { actions: Vec::new() },
        );
        assert_eq!(priority.kind(), GameActionKind::Priority);
        assert_eq!(priority.prompt, None);

        let attackers = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Attackers { options: Vec::new() },
        );
        assert_eq!(attackers.kind(), GameActionKind::Attackers);
        assert_eq!(attackers.prompt.as_deref(), Some("Declare attackers"));
    }

    #[test]
    fn choices_kind_and_prompt_cover_special_cases() {
        let counters = GameActionChoices::Counters {
            target: TargetView::Player {
                seat: SeatId::from_index(1),
                name: "Alice".to_owned(),
            },
            target_name: "Alice".to_owned(),
            min_total: 0,
            max_total: 1,
            available: Vec::new(),
            source: None,
        };
        assert_eq!(counters.kind(), GameActionKind::Counters);
        assert_eq!(counters.prompt(), Some("Alice"));

        let order = GameActionChoices::Order {
            description: "Put these on top".to_owned(),
            source: None,
            items: Vec::new(),
            private: true,
        };
        assert_eq!(order.kind(), GameActionKind::Order);
        assert_eq!(order.prompt(), Some("Put these on top"));
    }

    #[test]
    fn payload_kind_matches_payload_variant() {
        assert_eq!(
            GameActionPayload::Priority { action_index: 0 }.kind(),
            GameActionKind::Priority
        );
        assert_eq!(GameActionPayload::Objects(vec![]).kind(), GameActionKind::Objects);
        assert_eq!(
            GameActionPayload::ManaPayment(ManaPaymentInput {
                action: ManaPaymentAction::Confirm,
                source: None,
                ability_index: None,
            })
            .kind(),
            GameActionKind::ManaPayment
        );
    }
}
