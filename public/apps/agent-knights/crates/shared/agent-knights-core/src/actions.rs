use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Serialize, Serializer};

use crate::{
    error::CoreError,
    ids::{GameActionId, GameObjectId, SeatId},
    messaging::MessageRoundView,
    metadata::GameTerminal,
    state::{AttackTargetView, TargetView},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorConstraint {
    Any,
    SameColor,
    DistinctColors,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextRule {
    Any,
    KnownNames(Vec<String>),
}

impl TextRule {
    pub fn allows(&self, text: &str) -> bool {
        match self {
            TextRule::Any => true,
            TextRule::KnownNames(names) => {
                let trimmed = text.trim();
                names.iter().any(|name| name.eq_ignore_ascii_case(trimmed))
            }
        }
    }
}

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
        rule: TextRule,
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
        constraint: ColorConstraint,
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

    /// Mechanical cost/payment choices (mana plan steps and hybrid/Phyrexian
    /// pip announcements) that never deserve a journal thought.
    pub fn is_mechanical_cost(&self) -> bool {
        match self {
            GameActionChoices::ManaPayment { .. } => true,
            GameActionChoices::Options { description, .. } => description.starts_with("Choose how to pay pip "),
            GameActionChoices::Priority { .. }
            | GameActionChoices::Boolean { .. }
            | GameActionChoices::Number { .. }
            | GameActionChoices::Text { .. }
            | GameActionChoices::Objects { .. }
            | GameActionChoices::Order { .. }
            | GameActionChoices::Attackers { .. }
            | GameActionChoices::Blockers { .. }
            | GameActionChoices::Distribution { .. }
            | GameActionChoices::Colors { .. }
            | GameActionChoices::Counters { .. }
            | GameActionChoices::Partition { .. }
            | GameActionChoices::Proliferate { .. }
            | GameActionChoices::Targets { .. } => false,
        }
    }
}

/// Proof that a raw submission matched the pending action's offered choices.
///
/// The inner payload is private so downstream code can consume an accepted
/// action without re-validating it against the offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedGameAction(GameActionPayload);

impl AcceptedGameAction {
    pub fn payload(&self) -> &GameActionPayload { &self.0 }

    pub fn into_payload(self) -> GameActionPayload { self.0 }
}

impl From<AcceptedGameAction> for GameActionPayload {
    fn from(action: AcceptedGameAction) -> Self { action.0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingGameAction {
    pub action_id: GameActionId,
    pub seat: SeatId,
    pub expires_at: Option<DateTime<Utc>>,
    pub choices: GameActionChoices,
}

impl PendingGameAction {
    pub fn new(action_id: GameActionId, seat: SeatId, choices: GameActionChoices) -> Self {
        Self {
            action_id,
            seat,
            expires_at: None,
            choices,
        }
    }

    pub fn with_expires_at(mut self, expires_at: DateTime<Utc>) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

    pub fn prompt(&self) -> Option<&str> { self.choices.prompt() }

    pub fn kind(&self) -> GameActionKind { self.choices.kind() }

    /// Parse a raw submission against the offered choices. Anything that
    /// doesn't fit the offer is rejected here, before it reaches the engine.
    pub fn parse_submission(&self, payload: GameActionPayload) -> Result<AcceptedGameAction, CoreError> {
        self.check_submission(&payload)
            .map_err(|reason| CoreError::InvalidGameAction { reason })?;
        Ok(AcceptedGameAction(payload))
    }

    fn check_submission(&self, payload: &GameActionPayload) -> Result<(), String> {
        match (&self.choices, payload) {
            (GameActionChoices::Priority { actions }, GameActionPayload::Priority { action_index }) => {
                if actions.iter().any(|action| action.index == *action_index) {
                    Ok(())
                } else {
                    Err(format!("priority action index {action_index} is not offered"))
                }
            }
            (GameActionChoices::Priority { actions }, GameActionPayload::PassUntil(_)) => {
                if actions.iter().any(PriorityActionView::is_pass_priority) {
                    Ok(())
                } else {
                    Err("pass_until requires pass_priority to be offered".to_owned())
                }
            }
            (GameActionChoices::Boolean { can_accept, .. }, GameActionPayload::Boolean(value)) => {
                if *value && !*can_accept {
                    Err("this choice cannot be accepted".to_owned())
                } else {
                    Ok(())
                }
            }
            (GameActionChoices::Number { min, max, .. }, GameActionPayload::Number(value)) => {
                if value < min || value > max {
                    Err(format!("number {value} is outside {min}..={max}"))
                } else {
                    Ok(())
                }
            }
            (GameActionChoices::Text { rule, .. }, GameActionPayload::Text(text)) => {
                if rule.allows(text) {
                    Ok(())
                } else {
                    Err(format!("'{text}' is not one of the allowed values"))
                }
            }
            (
                GameActionChoices::Objects {
                    candidates, min, max, ..
                },
                GameActionPayload::Objects(ids),
            ) => {
                let mut seen = BTreeSet::new();
                for id in ids {
                    if !seen.insert(*id) {
                        return Err(format!("object {id} was selected more than once"));
                    }
                    let Some(candidate) = candidates.iter().find(|candidate| candidate.object_id == *id) else {
                        return Err(format!("object {id} is not a candidate for this choice"));
                    };
                    if !candidate.legal {
                        return Err(format!("object {} is not a legal choice", candidate.name));
                    }
                }
                if ids.len() < *min {
                    return Err(format!("select at least {min} object(s), got {}", ids.len()));
                }
                if let Some(max) = max {
                    if ids.len() > *max {
                        return Err(format!("select at most {max} object(s), got {}", ids.len()));
                    }
                }
                Ok(())
            }
            (GameActionChoices::Order { items, .. }, GameActionPayload::Objects(ids)) => {
                if ids.len() != items.len() {
                    return Err(format!("order requires {} object(s), got {}", items.len(), ids.len()));
                }
                let mut seen = BTreeSet::new();
                for id in ids {
                    if !seen.insert(*id) {
                        return Err(format!("object {id} appears more than once in the order"));
                    }
                    if !items.iter().any(|item| item.object_id == *id) {
                        return Err(format!("object {id} is not part of this order"));
                    }
                }
                Ok(())
            }
            (GameActionChoices::Options { options, min, max, .. }, GameActionPayload::Options(indices)) => {
                if indices.len() < *min || indices.len() > *max {
                    return Err(format!("select between {min} and {max} option(s), got {}", indices.len()));
                }
                let mut counts = std::collections::BTreeMap::new();
                for index in indices {
                    let Some(option) = options.iter().find(|option| option.index == *index) else {
                        return Err(format!("option index {index} is not offered"));
                    };
                    if !option.legal {
                        return Err(format!("option {} is not legal", option.description));
                    }
                    let count = counts.entry(*index).or_insert(0u32);
                    *count += 1;
                    if !option.repeatable && *count > 1 {
                        return Err(format!("option {} cannot be chosen repeatedly", option.description));
                    }
                    if let Some(max_count) = option.max_count {
                        if *count > max_count {
                            return Err(format!(
                                "option {} may be chosen at most {max_count} time(s)",
                                option.description
                            ));
                        }
                    }
                }
                Ok(())
            }
            (GameActionChoices::Attackers { options }, GameActionPayload::Attackers(attackers)) => {
                let mut declared = BTreeSet::new();
                for attacker in attackers {
                    if !declared.insert(attacker.creature) {
                        return Err(format!("creature {} was declared twice", attacker.creature));
                    }
                    let Some(option) = options.iter().find(|option| option.creature.object_id == attacker.creature) else {
                        return Err(format!("creature {} cannot attack", attacker.creature));
                    };
                    if !option
                        .valid_targets
                        .iter()
                        .any(|target| attack_target_matches(&attacker.target, target))
                    {
                        return Err(format!("{} cannot attack that target", option.creature.name));
                    }
                }
                for option in options {
                    if option.must_attack && !option.valid_targets.is_empty() && !declared.contains(&option.creature.object_id) {
                        return Err(format!("{} must attack", option.creature.name));
                    }
                }
                Ok(())
            }
            (GameActionChoices::Blockers { options }, GameActionPayload::Blockers(blockers)) => {
                let mut by_attacker = std::collections::BTreeMap::new();
                for blocker in blockers {
                    let Some(option) = options.iter().find(|option| option.attacker.object_id == blocker.attacker) else {
                        return Err(format!("attacker {} is not in this combat", blocker.attacker));
                    };
                    if !option
                        .valid_blockers
                        .iter()
                        .any(|candidate| candidate.object_id == blocker.blocker)
                    {
                        return Err(format!("{} cannot block {}", blocker.blocker, option.attacker.name));
                    }
                    *by_attacker.entry(blocker.attacker).or_insert(0usize) += 1;
                }
                for option in options {
                    let count = by_attacker.get(&option.attacker.object_id).copied().unwrap_or(0);
                    if count > 0 && count < option.min_blockers {
                        return Err(format!(
                            "{} requires at least {} blocker(s), got {count}",
                            option.attacker.name, option.min_blockers
                        ));
                    }
                }
                Ok(())
            }
            (
                GameActionChoices::Distribution {
                    total,
                    min_per_target,
                    targets,
                    ..
                },
                GameActionPayload::Distribution(distribution),
            ) => {
                let mut sum = 0u32;
                let mut seen: Vec<TargetInput> = Vec::new();
                for entry in distribution {
                    let Some(target) = targets
                        .iter()
                        .find(|target| target_input_matches(&entry.target, &target.target))
                    else {
                        return Err("distribution target is not offered".to_owned());
                    };
                    if seen.contains(&entry.target) {
                        return Err(format!("{} appears twice in the distribution", target.name));
                    }
                    seen.push(entry.target.clone());
                    if entry.amount < *min_per_target {
                        return Err(format!(
                            "{} needs at least {min_per_target}, got {}",
                            target.name, entry.amount
                        ));
                    }
                    sum = sum.saturating_add(entry.amount);
                }
                if sum != *total {
                    return Err(format!("distribution must total {total}, got {sum}"));
                }
                Ok(())
            }
            (
                GameActionChoices::Colors {
                    count,
                    constraint,
                    available_colors,
                    ..
                },
                GameActionPayload::Colors(colors),
            ) => {
                if colors.len() as u32 != *count {
                    return Err(format!("select {count} color(s), got {}", colors.len()));
                }
                let available: BTreeSet<String> = available_colors.iter().map(|color| normalize_color(color)).collect();
                let mut normalized = Vec::with_capacity(colors.len());
                for color in colors {
                    let name = normalize_color(color);
                    if !available.contains(&name) {
                        return Err(format!("color '{color}' is not available"));
                    }
                    normalized.push(name);
                }
                match constraint {
                    ColorConstraint::Any => {}
                    ColorConstraint::SameColor => {
                        if normalized.windows(2).any(|pair| pair[0] != pair[1]) {
                            return Err("all selected colors must be the same".to_owned());
                        }
                    }
                    ColorConstraint::DistinctColors => {
                        let required = normalized.len().min(available.len());
                        let unique = normalized.iter().collect::<BTreeSet<_>>();
                        if unique.len() != required {
                            return Err("selected colors must be distinct when possible".to_owned());
                        }
                    }
                }
                Ok(())
            }
            (
                GameActionChoices::Counters {
                    min_total,
                    max_total,
                    available,
                    ..
                },
                GameActionPayload::Counters(counters),
            ) => {
                let mut sum = 0u64;
                let mut seen = BTreeSet::new();
                for entry in counters {
                    if !seen.insert(entry.index) {
                        return Err(format!("counter index {} was listed twice", entry.index));
                    }
                    let Some(option) = available.iter().find(|option| option.index == entry.index) else {
                        return Err(format!("counter index {} is not offered", entry.index));
                    };
                    if entry.count > option.available {
                        return Err(format!("only {} {} counter(s) are available", option.available, option.name));
                    }
                    sum = sum.saturating_add(u64::from(entry.count));
                }
                if sum < *min_total || sum > *max_total {
                    return Err(format!("allocate between {min_total} and {max_total} counters, got {sum}"));
                }
                Ok(())
            }
            (GameActionChoices::Partition { cards, .. }, GameActionPayload::Partition(ids)) => {
                let mut seen = BTreeSet::new();
                for id in ids {
                    if !seen.insert(*id) {
                        return Err(format!("object {id} appears twice in the partition"));
                    }
                    if !cards.iter().any(|card| card.object_id == *id) {
                        return Err(format!("object {id} is not part of this partition"));
                    }
                }
                Ok(())
            }
            (GameActionChoices::Proliferate { permanents, players }, GameActionPayload::Proliferate(input)) => {
                let mut seen_permanents = BTreeSet::new();
                for permanent in &input.permanents {
                    if !seen_permanents.insert(*permanent) {
                        return Err(format!("permanent {permanent} was selected twice"));
                    }
                    if !permanents.iter().any(|option| option.object_id == *permanent) {
                        return Err(format!("permanent {permanent} cannot be proliferated"));
                    }
                }
                let mut seen_players = BTreeSet::new();
                for player in &input.players {
                    if !seen_players.insert(*player) {
                        return Err(format!("seat {player} was selected twice"));
                    }
                    if !players.iter().any(|option| option.seat == *player) {
                        return Err(format!("seat {player} cannot be proliferated"));
                    }
                }
                Ok(())
            }
            (GameActionChoices::Targets { requirements, .. }, GameActionPayload::Targets(targets)) => {
                validate_target_selection(requirements, targets)
            }
            (
                GameActionChoices::ManaPayment {
                    payable,
                    mana_ability_steps,
                    ..
                },
                GameActionPayload::ManaPayment(input),
            ) => match input.action {
                ManaPaymentAction::Confirm if !*payable => Err("mana payment plan is not payable".to_owned()),
                ManaPaymentAction::Activate => {
                    let (Some(source), Some(ability_index)) = (input.source, input.ability_index) else {
                        return Err("activate mana payment requires source and ability_index".to_owned());
                    };
                    let offered = mana_ability_steps
                        .iter()
                        .any(|step| step.source == source && step.ability_index == ability_index);
                    if !offered {
                        return Err("mana ability is not part of the offered payment plan".to_owned());
                    }
                    Ok(())
                }
                ManaPaymentAction::Confirm | ManaPaymentAction::Cancel | ManaPaymentAction::Auto => Ok(()),
            },
            (choices, payload) => Err(format!("expected {:?} action, got {:?}", choices.kind(), payload.kind())),
        }
    }

    /// A submission needs a journal thought unless it is routine plumbing
    /// (mana payment steps or passing priority).
    pub fn submission_is_significant(&self, payload: &GameActionPayload) -> bool {
        if self.choices.is_mechanical_cost() {
            return false;
        }
        match self.kind() {
            GameActionKind::ManaPayment => false,
            GameActionKind::Priority => match payload {
                GameActionPayload::Priority { action_index } => match &self.choices {
                    GameActionChoices::Priority { actions } => actions
                        .iter()
                        .find(|action| action.index == *action_index)
                        .map(|action| !action.is_pass_priority())
                        .unwrap_or(true),
                    _ => true,
                },
                GameActionPayload::PassUntil(_) => false,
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

    /// Deterministic legal fallback used when a seat misses its action deadline.
    /// Priority passes, optional choices decline, and multi-choice prompts take
    /// the smallest legal choice.
    pub fn default_submission(&self) -> GameActionPayload {
        match &self.choices {
            GameActionChoices::Priority { actions } => {
                let action_index = actions
                    .iter()
                    .find(|action| action.is_pass_priority())
                    .or_else(|| actions.first())
                    .map(|action| action.index)
                    .unwrap_or(0);
                GameActionPayload::Priority { action_index }
            }
            GameActionChoices::Boolean { .. } => GameActionPayload::Boolean(false),
            GameActionChoices::Number { min, .. } => GameActionPayload::Number(*min),
            GameActionChoices::Text { initial_value, rule, .. } => {
                let value = match rule {
                    TextRule::Any => initial_value.clone().unwrap_or_default(),
                    TextRule::KnownNames(names) => initial_value
                        .clone()
                        .filter(|value| rule.allows(value))
                        .or_else(|| names.first().cloned())
                        .unwrap_or_default(),
                };
                GameActionPayload::Text(value)
            }
            GameActionChoices::Objects { candidates, min, .. } => {
                let mut seen = BTreeSet::new();
                GameActionPayload::Objects(
                    candidates
                        .iter()
                        .filter(|candidate| candidate.legal)
                        .filter(|candidate| seen.insert(candidate.object_id))
                        .take(*min)
                        .map(|candidate| candidate.object_id)
                        .collect(),
                )
            }
            GameActionChoices::Options { options, min, .. } => {
                let mut indices = Vec::new();
                for option in options {
                    if indices.len() >= *min {
                        break;
                    }
                    if !option.legal {
                        continue;
                    }
                    let limit = if option.repeatable {
                        option.max_count.unwrap_or(u32::MAX)
                    } else {
                        1
                    };
                    let remaining = (*min - indices.len()) as u32;
                    for _ in 0..limit.min(remaining) {
                        indices.push(option.index);
                    }
                }
                GameActionPayload::Options(indices)
            }
            GameActionChoices::Order { items, .. } => {
                GameActionPayload::Objects(items.iter().map(|item| item.object_id).collect())
            }
            GameActionChoices::Attackers { options } => GameActionPayload::Attackers(
                options
                    .iter()
                    .filter(|option| option.must_attack)
                    .filter_map(|option| {
                        option.valid_targets.first().map(|target| AttackerInput {
                            creature: option.creature.object_id,
                            target: attack_target_input(target),
                        })
                    })
                    .collect(),
            ),
            GameActionChoices::Blockers { .. } => GameActionPayload::Blockers(Vec::new()),
            GameActionChoices::Distribution {
                total,
                min_per_target,
                targets,
                ..
            } => {
                let mut remaining = *total;
                let mut distribution = Vec::new();
                for (index, target) in targets.iter().enumerate() {
                    let targets_left = (targets.len() - index - 1) as u32;
                    let reserved = min_per_target.saturating_mul(targets_left);
                    let amount = remaining.saturating_sub(reserved).min(remaining);
                    if amount > 0 {
                        distribution.push(DistributionInput {
                            target: target_input(&target.target),
                            amount,
                        });
                    }
                    remaining -= amount;
                }
                GameActionPayload::Distribution(distribution)
            }
            GameActionChoices::Colors {
                count,
                constraint,
                available_colors,
                ..
            } => {
                let count = *count as usize;
                let mut colors = Vec::new();
                if count > 0 && !available_colors.is_empty() {
                    match constraint {
                        ColorConstraint::Any => {
                            for index in 0..count {
                                colors.push(available_colors[index % available_colors.len()].clone());
                            }
                        }
                        ColorConstraint::SameColor => colors = vec![available_colors[0].clone(); count],
                        ColorConstraint::DistinctColors => {
                            let mut seen = BTreeSet::new();
                            for color in available_colors {
                                if seen.insert(normalize_color(color)) {
                                    colors.push(color.clone());
                                    if colors.len() == count {
                                        break;
                                    }
                                }
                            }
                            while colors.len() < count {
                                colors.push(available_colors[0].clone());
                            }
                        }
                    }
                }
                GameActionPayload::Colors(colors)
            }
            GameActionChoices::Counters {
                min_total, available, ..
            } => {
                let mut remaining = *min_total;
                let mut counters = Vec::new();
                for option in available {
                    if remaining == 0 {
                        break;
                    }
                    let count = u64::from(option.available).min(remaining);
                    if count > 0 {
                        counters.push(CounterAllocationInput {
                            index: option.index,
                            count: count as u32,
                        });
                        remaining -= count;
                    }
                }
                GameActionPayload::Counters(counters)
            }
            GameActionChoices::Partition { .. } => GameActionPayload::Partition(Vec::new()),
            GameActionChoices::Proliferate { .. } => GameActionPayload::Proliferate(ProliferateInput {
                permanents: Vec::new(),
                players: Vec::new(),
            }),
            GameActionChoices::Targets { requirements, .. } => {
                let mut targets = Vec::new();
                for requirement in requirements {
                    targets.extend(default_targets_for_requirement(requirement));
                }
                GameActionPayload::Targets(targets)
            }
            GameActionChoices::ManaPayment { .. } => GameActionPayload::ManaPayment(ManaPaymentInput {
                action: ManaPaymentAction::Auto,
                source: None,
                ability_index: None,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriorityActionView {
    pub index: usize,
    pub kind: String,
    pub label: String,
}

impl PriorityActionView {
    pub fn is_pass_priority(&self) -> bool { self.kind == "pass_priority" }

    pub fn is_activate_mana_ability(&self) -> bool { self.kind == "activate_mana_ability" }

    pub fn is_play_land(&self) -> bool {
        match self.kind.as_str() {
            "play_land" | "play_land_back_face" => true,
            "pass_priority"
            | "keep_opening_hand"
            | "take_mulligan"
            | "choose_pregame_teammate"
            | "continue_pregame"
            | "begin_game"
            | "use_pregame_action"
            | "cast_spell"
            | "activate_ability"
            | "activate_mana_ability"
            | "turn_face_up"
            | "special_action"
            | "open_exiled_card_for_play"
            | "cast_exiled_card_face_down"
            | "shortcut_loop" => false,
            _ => false,
        }
    }

    pub fn is_cast_spell(&self) -> bool {
        match self.kind.as_str() {
            "cast_spell" | "cast_exiled_card_face_down" => true,
            "pass_priority"
            | "keep_opening_hand"
            | "take_mulligan"
            | "choose_pregame_teammate"
            | "continue_pregame"
            | "begin_game"
            | "use_pregame_action"
            | "activate_ability"
            | "play_land"
            | "play_land_back_face"
            | "activate_mana_ability"
            | "turn_face_up"
            | "special_action"
            | "open_exiled_card_for_play"
            | "shortcut_loop" => false,
            _ => false,
        }
    }

    pub fn is_routine_priority_action(&self) -> bool { self.is_pass_priority() || self.is_activate_mana_ability() }

    pub fn is_pregame_action(&self) -> bool {
        match self.kind.as_str() {
            "keep_opening_hand"
            | "take_mulligan"
            | "choose_pregame_teammate"
            | "continue_pregame"
            | "begin_game"
            | "use_pregame_action" => true,
            "pass_priority"
            | "cast_spell"
            | "activate_ability"
            | "play_land"
            | "play_land_back_face"
            | "activate_mana_ability"
            | "turn_face_up"
            | "special_action"
            | "open_exiled_card_for_play"
            | "cast_exiled_card_face_down"
            | "shortcut_loop" => false,
            _ => false,
        }
    }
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetInput {
    Player { seat: SeatId },
    Object { object_id: GameObjectId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttackTargetInput {
    Player { seat: SeatId },
    Planeswalker { object_id: GameObjectId },
    Battle { object_id: GameObjectId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AttackerInput {
    pub creature: GameObjectId,
    pub target: AttackTargetInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BlockerInput {
    pub blocker: GameObjectId,
    pub attacker: GameObjectId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DistributionInput {
    pub target: TargetInput,
    pub amount: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProliferateInput {
    pub permanents: Vec<GameObjectId>,
    pub players: Vec<SeatId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CounterAllocationInput {
    pub index: usize,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ManaPaymentAction {
    Confirm,
    Cancel,
    Activate,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ManaPaymentInput {
    pub action: ManaPaymentAction,
    pub source: Option<GameObjectId>,
    pub ability_index: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PassUntil {
    PhaseEnd,
    TurnEnd,
    NextStackChange,
}

/// Structured rejection of a game action that reached the engine validation
/// boundary. The pending action stays live so the seat can retry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionRejection {
    InvalidAttackers { reason: InvalidAttackersReason },
    InvalidBlockers { message: String },
    InvalidTargets { message: String },
    IllegalChoice { message: String },
    WrongResponseType,
    NoDecisionPending,
    Other { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvalidAttackersReason {
    AttackRequirementsUnderSatisfied,
    MustAttackNotDeclared { creature: GameObjectId },
    Other { message: String },
}

impl ActionRejection {
    pub fn other(message: impl Into<String>) -> Self { ActionRejection::Other { message: message.into() } }
}

impl std::fmt::Display for ActionRejection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionRejection::InvalidAttackers { reason } => match reason {
                InvalidAttackersReason::AttackRequirementsUnderSatisfied => write!(
                    formatter,
                    "invalid attackers: the declaration obeys fewer attack requirements than another legal declaration"
                ),
                InvalidAttackersReason::MustAttackNotDeclared { creature } => {
                    write!(formatter, "invalid attackers: creature {creature} must attack")
                }
                InvalidAttackersReason::Other { message } => write!(formatter, "invalid attackers: {message}"),
            },
            ActionRejection::InvalidBlockers { message } => write!(formatter, "invalid blockers: {message}"),
            ActionRejection::InvalidTargets { message } => write!(formatter, "invalid targets: {message}"),
            ActionRejection::IllegalChoice { message } => write!(formatter, "illegal choice: {message}"),
            ActionRejection::WrongResponseType => write!(formatter, "response type does not match the pending decision"),
            ActionRejection::NoDecisionPending => write!(formatter, "no decision is pending"),
            ActionRejection::Other { message } => write!(formatter, "{message}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameActionPayload {
    Priority { action_index: usize },
    PassUntil(PassUntil),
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

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum GameActionPayloadSerialized<'a> {
    Priority {
        action_index: usize,
    },
    PassUntil {
        until: PassUntil,
    },
    Boolean {
        value: bool,
    },
    Number {
        value: u32,
    },
    Text {
        text: &'a str,
    },
    Objects {
        object_ids: Vec<u64>,
    },
    Options {
        indices: &'a [usize],
    },
    Targets {
        targets: &'a [TargetInput],
    },
    Attackers {
        attackers: &'a [AttackerInput],
    },
    Blockers {
        blockers: &'a [BlockerInput],
    },
    Distribution {
        distribution: &'a [DistributionInput],
    },
    Colors {
        colors: &'a [String],
    },
    Counters {
        counters: &'a [CounterAllocationInput],
    },
    Partition {
        object_ids: Vec<u64>,
    },
    Proliferate {
        permanents: Vec<u64>,
        players: Vec<usize>,
    },
    ManaPayment {
        action: ManaPaymentAction,
        source: Option<u64>,
        ability_index: Option<usize>,
    },
}

impl Serialize for GameActionPayload {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let serialized = match self {
            GameActionPayload::Priority { action_index } => GameActionPayloadSerialized::Priority {
                action_index: *action_index,
            },
            GameActionPayload::PassUntil(until) => GameActionPayloadSerialized::PassUntil { until: *until },
            GameActionPayload::Boolean(value) => GameActionPayloadSerialized::Boolean { value: *value },
            GameActionPayload::Number(value) => GameActionPayloadSerialized::Number { value: *value },
            GameActionPayload::Text(text) => GameActionPayloadSerialized::Text { text },
            GameActionPayload::Objects(objects) => GameActionPayloadSerialized::Objects {
                object_ids: objects.iter().map(|object| object.raw()).collect(),
            },
            GameActionPayload::Options(indices) => GameActionPayloadSerialized::Options { indices },
            GameActionPayload::Targets(targets) => GameActionPayloadSerialized::Targets { targets },
            GameActionPayload::Attackers(attackers) => GameActionPayloadSerialized::Attackers { attackers },
            GameActionPayload::Blockers(blockers) => GameActionPayloadSerialized::Blockers { blockers },
            GameActionPayload::Distribution(distribution) => GameActionPayloadSerialized::Distribution { distribution },
            GameActionPayload::Colors(colors) => GameActionPayloadSerialized::Colors { colors },
            GameActionPayload::Counters(counters) => GameActionPayloadSerialized::Counters { counters },
            GameActionPayload::Partition(objects) => GameActionPayloadSerialized::Partition {
                object_ids: objects.iter().map(|object| object.raw()).collect(),
            },
            GameActionPayload::Proliferate(proliferate) => GameActionPayloadSerialized::Proliferate {
                permanents: proliferate.permanents.iter().map(|object| object.raw()).collect(),
                players: proliferate.players.iter().map(|seat| seat.index()).collect(),
            },
            GameActionPayload::ManaPayment(payment) => GameActionPayloadSerialized::ManaPayment {
                action: payment.action,
                source: payment.source.map(GameObjectId::raw),
                ability_index: payment.ability_index,
            },
        };
        serialized.serialize(serializer)
    }
}

impl GameActionPayload {
    pub fn kind(&self) -> GameActionKind {
        match self {
            GameActionPayload::Priority { .. } | GameActionPayload::PassUntil(_) => GameActionKind::Priority,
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
    /// The seat has been eliminated but the game is still running.
    Eliminated,
    Terminal(GameTerminal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionOutcome {
    pub action_id: GameActionId,
    pub seat: SeatId,
}

fn validate_target_selection(requirements: &[TargetRequirementView], targets: &[TargetInput]) -> Result<(), String> {
    let extra_budget = requirements
        .iter()
        .map(|requirement| requirement.additional_target_budget)
        .max()
        .unwrap_or(0);
    let mut counts = Vec::with_capacity(requirements.len());
    if assign_target_counts(requirements, targets, 0, 0, 0, extra_budget, &mut counts) {
        Ok(())
    } else {
        Err("target selection does not satisfy the targeting requirements".to_owned())
    }
}

fn assign_target_counts(
    requirements: &[TargetRequirementView],
    targets: &[TargetInput],
    index: usize,
    cursor: usize,
    used_extra: usize,
    extra_budget: usize,
    counts: &mut Vec<usize>,
) -> bool {
    if index == requirements.len() {
        return cursor == targets.len();
    }
    let requirement = &requirements[index];
    let remaining = targets.len().saturating_sub(cursor);
    let future_min: usize = requirements[index + 1..].iter().map(|next| next.min_targets).sum();
    let max_for_requirement = requirement.max_targets.unwrap_or(remaining).min(remaining);
    if requirement.min_targets > max_for_requirement {
        return false;
    }
    for count in (requirement.min_targets..=max_for_requirement).rev() {
        if remaining.saturating_sub(count) < future_min {
            continue;
        }
        let original_max = requirement
            .max_targets
            .map(|max| max.saturating_sub(requirement.additional_target_budget));
        let extra = original_max.map_or(0, |max| count.saturating_sub(max));
        if used_extra.saturating_add(extra) > extra_budget {
            continue;
        }
        let slice = &targets[cursor..cursor + count];
        if !target_slice_matches_requirement(requirement, slice) {
            continue;
        }
        counts.push(count);
        if assign_target_counts(
            requirements,
            targets,
            index + 1,
            cursor + count,
            used_extra + extra,
            extra_budget,
            counts,
        ) {
            return true;
        }
        counts.pop();
    }
    false
}

fn target_slice_matches_requirement(requirement: &TargetRequirementView, slice: &[TargetInput]) -> bool {
    if slice.len() < requirement.min_targets {
        return false;
    }
    if let Some(max) = requirement.max_targets {
        if slice.len() > max {
            return false;
        }
    }
    if slice
        .iter()
        .enumerate()
        .any(|(index, target)| slice[..index].contains(target))
    {
        return false;
    }
    if !slice.iter().all(|target| requirement_allows_target(requirement, target)) {
        return false;
    }
    if !requirement.legal_target_sets.is_empty() {
        let matches_set = requirement.legal_target_sets.iter().any(|set| {
            slice
                .iter()
                .all(|target| set.iter().any(|view| target_input_matches(target, view)))
        });
        if !matches_set {
            return false;
        }
    }
    true
}

fn requirement_allows_target(requirement: &TargetRequirementView, target: &TargetInput) -> bool {
    if !requirement.legal_targets.is_empty() {
        return requirement
            .legal_targets
            .iter()
            .any(|view| target_input_matches(target, view));
    }
    requirement
        .legal_target_sets
        .iter()
        .flatten()
        .any(|view| target_input_matches(target, view))
}

fn default_targets_for_requirement(requirement: &TargetRequirementView) -> Vec<TargetInput> {
    let max = requirement.max_targets;
    let dedupe = |views: &[TargetView]| -> Vec<TargetInput> {
        let mut picked: Vec<TargetInput> = Vec::new();
        for view in views {
            let input = target_input(view);
            if requirement_allows_target(requirement, &input) && !picked.contains(&input) {
                picked.push(input);
            }
        }
        picked
    };
    if requirement.min_targets == 0 {
        return Vec::new();
    }
    for set in &requirement.legal_target_sets {
        let mut picked = dedupe(set);
        if let Some(max) = max {
            picked.truncate(max);
        }
        if picked.len() >= requirement.min_targets {
            return picked;
        }
    }
    let mut picked = dedupe(&requirement.legal_targets);
    picked.truncate(requirement.min_targets.min(max.unwrap_or(usize::MAX)));
    picked
}

fn target_input(view: &TargetView) -> TargetInput {
    match view {
        TargetView::Player { seat, .. } => TargetInput::Player { seat: *seat },
        TargetView::Object { object_id, .. } => TargetInput::Object { object_id: *object_id },
    }
}

fn attack_target_input(view: &AttackTargetView) -> AttackTargetInput {
    match view {
        AttackTargetView::Player { seat, .. } => AttackTargetInput::Player { seat: *seat },
        AttackTargetView::Planeswalker { object_id, .. } => AttackTargetInput::Planeswalker { object_id: *object_id },
        AttackTargetView::Battle { object_id, .. } => AttackTargetInput::Battle { object_id: *object_id },
    }
}

fn attack_target_matches(input: &AttackTargetInput, view: &AttackTargetView) -> bool {
    match (input, view) {
        (AttackTargetInput::Player { seat: input }, AttackTargetView::Player { seat: view, .. }) => input == view,
        (AttackTargetInput::Planeswalker { object_id: input }, AttackTargetView::Planeswalker { object_id: view, .. })
        | (AttackTargetInput::Battle { object_id: input }, AttackTargetView::Battle { object_id: view, .. }) => input == view,
        (AttackTargetInput::Player { .. }, AttackTargetView::Planeswalker { .. } | AttackTargetView::Battle { .. })
        | (AttackTargetInput::Planeswalker { .. } | AttackTargetInput::Battle { .. }, AttackTargetView::Player { .. })
        | (AttackTargetInput::Planeswalker { .. }, AttackTargetView::Battle { .. })
        | (AttackTargetInput::Battle { .. }, AttackTargetView::Planeswalker { .. }) => false,
    }
}

fn target_input_matches(input: &TargetInput, view: &TargetView) -> bool {
    match (input, view) {
        (TargetInput::Player { seat: input }, TargetView::Player { seat: view, .. }) => input == view,
        (TargetInput::Object { object_id: input }, TargetView::Object { object_id: view, .. }) => input == view,
        (TargetInput::Player { .. }, TargetView::Object { .. }) | (TargetInput::Object { .. }, TargetView::Player { .. }) => {
            false
        }
    }
}

fn normalize_color(raw: &str) -> String {
    let lowered = raw.trim().to_ascii_lowercase();
    match lowered.as_str() {
        "w" => "white".to_owned(),
        "u" => "blue".to_owned(),
        "b" => "black".to_owned(),
        "r" => "red".to_owned(),
        "g" => "green".to_owned(),
        _ => lowered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_payload_serializes_the_tagged_wire_shape() {
        let cases = vec![
            (
                GameActionPayload::Priority { action_index: 2 },
                serde_json::json!({"kind": "priority", "action_index": 2}),
            ),
            (
                GameActionPayload::PassUntil(PassUntil::NextStackChange),
                serde_json::json!({"kind": "pass_until", "until": "next_stack_change"}),
            ),
            (
                GameActionPayload::Boolean(true),
                serde_json::json!({"kind": "boolean", "value": true}),
            ),
            (
                GameActionPayload::Number(4),
                serde_json::json!({"kind": "number", "value": 4}),
            ),
            (
                GameActionPayload::Text("plains".to_owned()),
                serde_json::json!({"kind": "text", "text": "plains"}),
            ),
            (
                GameActionPayload::Objects(vec![GameObjectId::from_raw(7), GameObjectId::from_raw(8)]),
                serde_json::json!({"kind": "objects", "object_ids": [7, 8]}),
            ),
            (
                GameActionPayload::Options(vec![0, 2]),
                serde_json::json!({"kind": "options", "indices": [0, 2]}),
            ),
            (
                GameActionPayload::Targets(vec![TargetInput::Object {
                    object_id: GameObjectId::from_raw(9),
                }]),
                serde_json::json!({"kind": "targets", "targets": [{"kind": "object", "object_id": 9}]}),
            ),
            (
                GameActionPayload::Attackers(vec![AttackerInput {
                    creature: GameObjectId::from_raw(10),
                    target: AttackTargetInput::Player {
                        seat: SeatId::from_index(1),
                    },
                }]),
                serde_json::json!({
                    "kind": "attackers",
                    "attackers": [{"creature": 10, "target": {"kind": "player", "seat": 1}}]
                }),
            ),
            (
                GameActionPayload::Blockers(vec![BlockerInput {
                    blocker: GameObjectId::from_raw(11),
                    attacker: GameObjectId::from_raw(12),
                }]),
                serde_json::json!({
                    "kind": "blockers",
                    "blockers": [{"blocker": 11, "attacker": 12}]
                }),
            ),
            (
                GameActionPayload::Distribution(vec![DistributionInput {
                    target: TargetInput::Player {
                        seat: SeatId::from_index(0),
                    },
                    amount: 3,
                }]),
                serde_json::json!({
                    "kind": "distribution",
                    "distribution": [{"target": {"kind": "player", "seat": 0}, "amount": 3}]
                }),
            ),
            (
                GameActionPayload::Colors(vec!["red".to_owned()]),
                serde_json::json!({"kind": "colors", "colors": ["red"]}),
            ),
            (
                GameActionPayload::Counters(vec![CounterAllocationInput { index: 1, count: 2 }]),
                serde_json::json!({"kind": "counters", "counters": [{"index": 1, "count": 2}]}),
            ),
            (
                GameActionPayload::Partition(vec![GameObjectId::from_raw(13)]),
                serde_json::json!({"kind": "partition", "object_ids": [13]}),
            ),
            (
                GameActionPayload::Proliferate(ProliferateInput {
                    permanents: vec![GameObjectId::from_raw(14)],
                    players: vec![SeatId::from_index(2)],
                }),
                serde_json::json!({"kind": "proliferate", "permanents": [14], "players": [2]}),
            ),
            (
                GameActionPayload::ManaPayment(ManaPaymentInput {
                    action: ManaPaymentAction::Activate,
                    source: Some(GameObjectId::from_raw(15)),
                    ability_index: Some(1),
                }),
                serde_json::json!({
                    "kind": "mana_payment",
                    "action": "activate",
                    "source": 15,
                    "ability_index": 1
                }),
            ),
        ];

        for (payload, expected) in cases {
            assert_eq!(serde_json::to_value(&payload).unwrap(), expected);
        }
    }

    #[test]
    fn pending_action_derives_prompt_and_kind() {
        let priority = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority { actions: Vec::new() },
        );
        assert_eq!(priority.kind(), GameActionKind::Priority);
        assert_eq!(priority.prompt(), None);

        let attackers = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Attackers { options: Vec::new() },
        );
        assert_eq!(attackers.kind(), GameActionKind::Attackers);
        assert_eq!(attackers.prompt(), Some("Declare attackers"));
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
    fn validation_rejects_unoffered_choices() {
        let priority = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority {
                actions: vec![PriorityActionView {
                    index: 0,
                    kind: "pass_priority".to_owned(),
                    label: "Pass priority".to_owned(),
                }],
            },
        );
        let accepted = priority
            .parse_submission(GameActionPayload::Priority { action_index: 0 })
            .unwrap();
        assert_eq!(accepted.payload().kind(), GameActionKind::Priority);
        assert!(
            priority
                .parse_submission(GameActionPayload::Priority { action_index: 1 })
                .is_err()
        );
        let pass_until = priority
            .parse_submission(GameActionPayload::PassUntil(PassUntil::TurnEnd))
            .unwrap();
        assert!(!priority.submission_is_significant(pass_until.payload()));
        assert!(priority.parse_submission(GameActionPayload::Boolean(true)).is_err());

        let objects = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Objects {
                description: "Discard".to_owned(),
                source: None,
                candidates: vec![
                    SelectableObjectView {
                        object_id: GameObjectId::from_raw(1),
                        name: "Legal".to_owned(),
                        legal: true,
                    },
                    SelectableObjectView {
                        object_id: GameObjectId::from_raw(2),
                        name: "Illegal".to_owned(),
                        legal: false,
                    },
                ],
                min: 1,
                max: Some(1),
                allow_partial_completion: false,
            },
        );
        assert!(objects.parse_submission(GameActionPayload::Objects(Vec::new())).is_err());
        assert!(
            objects
                .parse_submission(GameActionPayload::Objects(vec![GameObjectId::from_raw(2)]))
                .is_err()
        );
        assert!(
            objects
                .parse_submission(GameActionPayload::Objects(vec![GameObjectId::from_raw(1)]))
                .is_ok()
        );

        let attackers = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Attackers {
                options: vec![AttackerOptionView {
                    creature: ObjectOptionView {
                        object_id: GameObjectId::from_raw(10),
                        name: "Bear".to_owned(),
                    },
                    valid_targets: vec![AttackTargetView::Player {
                        seat: SeatId::from_index(1),
                        name: "Bob".to_owned(),
                    }],
                    must_attack: false,
                }],
            },
        );
        let illegal_attacker = GameActionPayload::Attackers(vec![AttackerInput {
            creature: GameObjectId::from_raw(10),
            target: AttackTargetInput::Player {
                seat: SeatId::from_index(2),
            },
        }]);
        assert!(attackers.parse_submission(illegal_attacker).is_err());
        let legal_attacker = GameActionPayload::Attackers(vec![AttackerInput {
            creature: GameObjectId::from_raw(10),
            target: AttackTargetInput::Player {
                seat: SeatId::from_index(1),
            },
        }]);
        assert!(attackers.parse_submission(legal_attacker).is_ok());
    }

    #[test]
    fn mechanical_cost_options_are_not_significant() {
        let options = vec![OptionView {
            index: 0,
            description: "{B}".to_owned(),
            legal: true,
            point_cost: 1,
            repeatable: false,
            max_count: None,
        }];
        let hybrid = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Options {
                description: "Choose how to pay pip 1 of The Great Goblin".to_owned(),
                source: None,
                options: options.clone(),
                min: 1,
                max: 1,
            },
        );
        assert!(hybrid.choices.is_mechanical_cost());
        assert!(!hybrid.submission_is_significant(&GameActionPayload::Options(vec![0])));

        let mode = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Options {
                description: "Choose a mode".to_owned(),
                source: None,
                options,
                min: 1,
                max: 1,
            },
        );
        assert!(!mode.choices.is_mechanical_cost());
        assert!(mode.submission_is_significant(&GameActionPayload::Options(vec![0])));

        let mana = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::ManaPayment {
                subject: "Pay for Sol Ring".to_owned(),
                source: None,
                payable: true,
                plan_id: 1,
                request_hash: 2,
                life_to_pay: 0,
                mana_ability_steps: Vec::new(),
                warnings: Vec::new(),
            },
        );
        assert!(mana.choices.is_mechanical_cost());
    }

    #[test]
    fn default_submission_is_a_legal_fallback() {
        let priority = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority {
                actions: vec![
                    PriorityActionView {
                        index: 0,
                        kind: "cast_spell".to_owned(),
                        label: "Cast".to_owned(),
                    },
                    PriorityActionView {
                        index: 1,
                        kind: "pass_priority".to_owned(),
                        label: "Pass".to_owned(),
                    },
                ],
            },
        );
        let payload = priority.default_submission();
        assert_eq!(payload, GameActionPayload::Priority { action_index: 1 });
        assert!(priority.parse_submission(payload).is_ok());

        let boolean = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Boolean {
                description: "May draw?".to_owned(),
                can_accept: true,
                source: None,
                source_name: None,
            },
        );
        let payload = boolean.default_submission();
        assert_eq!(payload, GameActionPayload::Boolean(false));
        assert!(boolean.parse_submission(payload).is_ok());

        let objects = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Objects {
                description: "Discard".to_owned(),
                source: None,
                candidates: vec![
                    SelectableObjectView {
                        object_id: GameObjectId::from_raw(1),
                        name: "A".to_owned(),
                        legal: true,
                    },
                    SelectableObjectView {
                        object_id: GameObjectId::from_raw(2),
                        name: "B".to_owned(),
                        legal: false,
                    },
                ],
                min: 1,
                max: Some(1),
                allow_partial_completion: false,
            },
        );
        let payload = objects.default_submission();
        assert_eq!(payload, GameActionPayload::Objects(vec![GameObjectId::from_raw(1)]));
        assert!(objects.parse_submission(payload).is_ok());
    }

    #[test]
    fn priority_submission_matches_offered_indices_not_positions() {
        let priority = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority {
                actions: vec![PriorityActionView {
                    index: 5,
                    kind: "pass_priority".to_owned(),
                    label: "Pass".to_owned(),
                }],
            },
        );
        assert!(
            priority
                .parse_submission(GameActionPayload::Priority { action_index: 0 })
                .is_err()
        );
        assert!(
            priority
                .parse_submission(GameActionPayload::Priority { action_index: 5 })
                .is_ok()
        );
        assert_eq!(priority.default_submission(), GameActionPayload::Priority { action_index: 5 });
    }

    #[test]
    fn priority_action_predicates_cover_routine_and_pregame_actions() {
        let action = |kind: &str| PriorityActionView {
            index: 0,
            kind: kind.to_owned(),
            label: String::new(),
        };
        assert!(action("pass_priority").is_pass_priority());
        assert!(action("pass_priority").is_routine_priority_action());
        assert!(action("activate_mana_ability").is_routine_priority_action());
        assert!(!action("cast_spell").is_routine_priority_action());
        assert!(action("keep_opening_hand").is_pregame_action());
        assert!(!action("pass_priority").is_pregame_action());
    }

    #[test]
    fn text_rule_rejects_unknown_names_and_empty_known_sets() {
        let choices = |rule: TextRule| GameActionChoices::Text {
            description: "Name a card".to_owned(),
            placeholder: None,
            initial_value: Some("not allowed".to_owned()),
            rule,
            source: None,
        };

        let known = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            choices(TextRule::KnownNames(vec!["Sol Ring".to_owned()])),
        );
        assert!(known.parse_submission(GameActionPayload::Text("Sol Ring".to_owned())).is_ok());
        assert!(
            known
                .parse_submission(GameActionPayload::Text("not allowed".to_owned()))
                .is_err()
        );
        assert_eq!(known.default_submission(), GameActionPayload::Text("Sol Ring".to_owned()));
        assert!(known.parse_submission(known.default_submission()).is_ok());

        let empty = PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            choices(TextRule::KnownNames(Vec::new())),
        );
        assert!(
            empty
                .parse_submission(GameActionPayload::Text("anything".to_owned()))
                .is_err()
        );

        let any = PendingGameAction::new(GameActionId::new(), SeatId::from_index(0), choices(TextRule::Any));
        assert!(any.parse_submission(GameActionPayload::Text("anything".to_owned())).is_ok());
    }

    #[test]
    fn color_constraint_validation_and_default_submission_agree() {
        let action = |constraint: ColorConstraint, count: u32, available_colors: Vec<&str>| {
            PendingGameAction::new(
                GameActionId::new(),
                SeatId::from_index(0),
                GameActionChoices::Colors {
                    description: "Choose colors".to_owned(),
                    source: None,
                    count,
                    constraint,
                    available_colors: available_colors.into_iter().map(str::to_owned).collect(),
                },
            )
        };

        let same = action(ColorConstraint::SameColor, 3, vec!["white", "blue"]);
        assert!(
            same.parse_submission(GameActionPayload::Colors(vec!["white".to_owned(); 3]))
                .is_ok()
        );
        assert!(
            same.parse_submission(GameActionPayload::Colors(vec![
                "white".to_owned(),
                "blue".to_owned(),
                "white".to_owned()
            ]))
            .is_err()
        );
        let fallback = same.default_submission();
        assert!(same.parse_submission(fallback).is_ok());

        let distinct = action(ColorConstraint::DistinctColors, 2, vec!["white", "blue"]);
        assert!(
            distinct
                .parse_submission(GameActionPayload::Colors(vec!["white".to_owned(), "blue".to_owned()]))
                .is_ok()
        );
        assert!(
            distinct
                .parse_submission(GameActionPayload::Colors(vec!["white".to_owned(), "white".to_owned()]))
                .is_err()
        );
        let fallback = distinct.default_submission();
        assert!(distinct.parse_submission(fallback).is_ok());

        let distinct_with_duplicates = action(ColorConstraint::DistinctColors, 2, vec!["white", "W", "blue"]);
        let fallback = distinct_with_duplicates.default_submission();
        assert_eq!(
            fallback,
            GameActionPayload::Colors(vec!["white".to_owned(), "blue".to_owned()])
        );
        assert!(distinct_with_duplicates.parse_submission(fallback).is_ok());

        let impossible = action(ColorConstraint::DistinctColors, 3, vec!["white", "blue"]);
        let fallback = impossible.default_submission();
        assert_eq!(
            fallback,
            GameActionPayload::Colors(vec!["white".to_owned(), "blue".to_owned(), "white".to_owned()])
        );
        assert!(impossible.parse_submission(fallback).is_ok());
    }

    #[test]
    fn targets_validate_each_requirement_uniqueness_and_budget() {
        let requirement =
            |min_targets: usize, max_targets: Option<usize>, legal: Vec<u64>, budget: usize| TargetRequirementView {
                description: "target".to_owned(),
                min_targets,
                max_targets,
                legal_targets: legal
                    .into_iter()
                    .map(|object_id| TargetView::Object {
                        object_id: GameObjectId::from_raw(object_id),
                        name: format!("object {object_id}"),
                    })
                    .collect(),
                legal_target_sets: Vec::new(),
                additional_target_budget: budget,
            };
        let target = |object_id: u64| TargetInput::Object {
            object_id: GameObjectId::from_raw(object_id),
        };
        let action = |requirements: Vec<TargetRequirementView>| {
            PendingGameAction::new(
                GameActionId::new(),
                SeatId::from_index(0),
                GameActionChoices::Targets {
                    context: "Choose targets".to_owned(),
                    source: None,
                    requirements,
                },
            )
        };

        let two_requirements = action(vec![
            requirement(1, Some(1), vec![1, 2], 0),
            requirement(1, Some(1), vec![2, 3], 0),
        ]);
        assert!(
            two_requirements
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(3)]))
                .is_ok()
        );
        assert!(
            two_requirements
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(1)]))
                .is_err()
        );
        assert!(
            two_requirements
                .parse_submission(GameActionPayload::Targets(vec![target(1)]))
                .is_err()
        );
        assert!(
            two_requirements
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(2), target(3)]))
                .is_err()
        );

        let single_multi = action(vec![requirement(1, Some(2), vec![1, 2], 0)]);
        assert!(
            single_multi
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(1)]))
                .is_err()
        );
        assert!(
            single_multi
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(2)]))
                .is_ok()
        );

        let budgeted = action(vec![
            requirement(1, Some(2), vec![1, 2], 1),
            requirement(1, Some(2), vec![3, 4], 1),
        ]);
        assert!(
            budgeted
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(2), target(3), target(4)]))
                .is_err()
        );
        let shared_budget = action(vec![
            requirement(1, Some(3), vec![1, 2], 2),
            requirement(1, Some(3), vec![3, 4], 2),
        ]);
        assert!(
            shared_budget
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(2), target(3), target(4)]))
                .is_ok()
        );
        let unbudgeted = action(vec![requirement(1, Some(1), vec![1, 2], 0)]);
        assert!(
            unbudgeted
                .parse_submission(GameActionPayload::Targets(vec![target(1), target(2)]))
                .is_err()
        );

        let fallback = two_requirements.default_submission();
        assert!(two_requirements.parse_submission(fallback).is_ok());
    }

    #[test]
    fn payload_kind_matches_payload_variant() {
        assert_eq!(
            GameActionPayload::Priority { action_index: 0 }.kind(),
            GameActionKind::Priority
        );
        assert_eq!(
            GameActionPayload::PassUntil(PassUntil::PhaseEnd).kind(),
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
