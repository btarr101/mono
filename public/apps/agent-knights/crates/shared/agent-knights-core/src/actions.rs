use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Serialize, Serializer};

use crate::{
    error::CoreError,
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
    pub prompt: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub choices: GameActionChoices,
}

impl PendingGameAction {
    pub fn new(action_id: GameActionId, seat: SeatId, choices: GameActionChoices) -> Self {
        let prompt = choices.prompt().map(str::to_string);
        Self {
            action_id,
            seat,
            prompt,
            expires_at: None,
            choices,
        }
    }

    pub fn with_expires_at(mut self, expires_at: DateTime<Utc>) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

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
                if *action_index < actions.len() {
                    Ok(())
                } else {
                    Err(format!("priority action index {action_index} is out of range"))
                }
            }
            (GameActionChoices::Priority { actions }, GameActionPayload::PassUntil(_)) => {
                if actions.iter().any(|action| action.kind == "pass_priority") {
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
            (
                GameActionChoices::Text {
                    require_known_value,
                    allowed_names,
                    ..
                },
                GameActionPayload::Text(text),
            ) => {
                if *require_known_value {
                    if let Some(allowed) = allowed_names {
                        if !allowed.iter().any(|name| name.eq_ignore_ascii_case(text.trim())) {
                            return Err(format!("'{text}' is not one of the allowed values"));
                        }
                    }
                }
                Ok(())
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
                    same_color,
                    distinct_colors,
                    available_colors,
                    ..
                },
                GameActionPayload::Colors(colors),
            ) => {
                if colors.len() as u32 != *count {
                    return Err(format!("select {count} color(s), got {}", colors.len()));
                }
                let mut normalized = Vec::with_capacity(colors.len());
                for color in colors {
                    let name = normalize_color(color);
                    if !available_colors
                        .iter()
                        .any(|available| available.eq_ignore_ascii_case(&name) || normalize_color(available) == name)
                    {
                        return Err(format!("color '{color}' is not available"));
                    }
                    normalized.push(name);
                }
                if *same_color && normalized.iter().any(|color| color != &normalized[0]) {
                    return Err("all selected colors must be the same".to_owned());
                }
                if *distinct_colors && available_colors.len() >= normalized.len() {
                    let unique = normalized.iter().collect::<BTreeSet<_>>();
                    if unique.len() != normalized.len() {
                        return Err("selected colors must be distinct".to_owned());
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
                for target in targets {
                    let legal = requirements.iter().any(|requirement| {
                        requirement
                            .legal_targets
                            .iter()
                            .any(|view| target_input_matches(target, view))
                            || requirement
                                .legal_target_sets
                                .iter()
                                .any(|set| set.iter().any(|view| target_input_matches(target, view)))
                    });
                    if !legal {
                        return Err("target is not legal for this choice".to_owned());
                    }
                }
                let min_total: usize = requirements.iter().map(|requirement| requirement.min_targets).sum();
                let max_total: Option<usize> = requirements
                    .iter()
                    .try_fold(0usize, |total, requirement| requirement.max_targets.map(|max| total + max));
                if targets.len() < min_total {
                    return Err(format!("select at least {min_total} target(s), got {}", targets.len()));
                }
                if let Some(max_total) = max_total {
                    if targets.len() > max_total {
                        return Err(format!("select at most {max_total} target(s), got {}", targets.len()));
                    }
                }
                if let [requirement] = requirements.as_slice() {
                    if !requirement.legal_target_sets.is_empty() {
                        let matches_set = requirement.legal_target_sets.iter().any(|set| {
                            set.len() == targets.len()
                                && set
                                    .iter()
                                    .all(|view| targets.iter().any(|target| target_input_matches(target, view)))
                        });
                        if !matches_set {
                            return Err("target selection does not match a legal target set".to_owned());
                        }
                    }
                }
                Ok(())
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
                        .get(*action_index)
                        .map(|action| action.kind != "pass_priority")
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
                    .find(|action| action.kind == "pass_priority")
                    .or_else(|| actions.first())
                    .map(|action| action.index)
                    .unwrap_or(0);
                GameActionPayload::Priority { action_index }
            }
            GameActionChoices::Boolean { .. } => GameActionPayload::Boolean(false),
            GameActionChoices::Number { min, .. } => GameActionPayload::Number(*min),
            GameActionChoices::Text {
                initial_value,
                allowed_names,
                ..
            } => GameActionPayload::Text(
                initial_value
                    .clone()
                    .or_else(|| allowed_names.as_ref().and_then(|names| names.first().cloned()))
                    .unwrap_or_default(),
            ),
            GameActionChoices::Objects { candidates, min, .. } => GameActionPayload::Objects(
                candidates
                    .iter()
                    .filter(|candidate| candidate.legal)
                    .take(*min)
                    .map(|candidate| candidate.object_id)
                    .collect(),
            ),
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
                same_color,
                distinct_colors,
                available_colors,
                ..
            } => {
                let count = *count as usize;
                let mut colors = Vec::new();
                if count > 0 && !available_colors.is_empty() {
                    if *same_color {
                        colors = vec![available_colors[0].clone(); count];
                    } else if *distinct_colors {
                        for index in 0..count {
                            colors.push(available_colors.get(index).unwrap_or(&available_colors[0]).clone());
                        }
                    } else {
                        for index in 0..count {
                            colors.push(available_colors[index % available_colors.len()].clone());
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
                    let picked: Vec<TargetView> = if let Some(set) = requirement.legal_target_sets.first() {
                        set.clone()
                    } else {
                        requirement
                            .legal_targets
                            .iter()
                            .take(requirement.min_targets)
                            .cloned()
                            .collect()
                    };
                    let picked = match requirement.max_targets {
                        Some(max) => picked.into_iter().take(max).collect::<Vec<_>>(),
                        None => picked,
                    };
                    targets.extend(picked.iter().map(target_input));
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

    pub fn from_attackers_message(message: String) -> Self {
        if message.contains("obeys fewer attack requirements") {
            ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::AttackRequirementsUnderSatisfied,
            }
        } else {
            ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::Other { message },
            }
        }
    }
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
