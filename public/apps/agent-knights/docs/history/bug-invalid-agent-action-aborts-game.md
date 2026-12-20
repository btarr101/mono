# Bug: invalid agent action aborts the entire game

Live QA on game `e774cce8-6c47-4b73-bb6b-67cacfcd16d8` (2026-12-20, Round 8,
Turn 1, bent's declare-attackers step).

## What happened

- `Putrid Goblin` was goaded and had an attack requirement.
- bent submitted four attackers, all targeting NineTailsAo (seat 2):
  `Attackers([{ creature: 468, target: seat 2 }, ...])`.
- Ironsmith rejected the declaration with:

  ```text
  engine error: Response error: Invalid attackers: The declaration obeys fewer attack requirements than another legal declaration
  ```

- `Game::fail` marked the game `Aborted`, cleared the pending action, and persisted
  the terminal state. The game was unrecoverable without replaying or restarting,
  even though this was a bad seat response, not an engine failure.

## Root cause

### 1. Core preview accepted the declaration

`PendingGameAction::check_submission` for `GameActionChoices::Attackers` only
checks:

- every declared creature is in `options`,
- each declared creature's target is in that option's `valid_targets`,
- every `must_attack` creature with non-empty `valid_targets` is declared.

`AttackerOptionView` only carries `must_attack: bool` and per-creature
`valid_targets`. It has no representation of "this creature must attack this
specific player/planeswalker", conditional/group attack requirements, or the
CR 508.1d requirement-maximization comparison. So the agent-facing preview looked
legal enough to pass core parsing, while Ironsmith rejected it later.

### 2. The game commits and consumes the pending action before engine validation

`Game::submit_game_action` currently:

1. validates only through `PendingGameAction::parse_submission`,
2. appends the action to the store (`store.append_game_action`),
3. removes `inner.pending` and clears `pending_seat`,
4. sends the accepted payload to the engine.

There is no rejection path after step 4. Once the engine says no, the pending
action is already gone and the action is already in the persisted action log.

### 3. Every engine error is treated as fatal

`IronsmithDecisionBridge` sends the decision response to Ironsmith.
`prepare_attacker_declarations` returns
`ResponseError::InvalidAttackers("...")`, which becomes
`GameLoopError::ResponseError` out of `execute_turn_with`.

`run_ironsmith_engine` maps that to a terminal engine event:

```rust
Err(error) => {
    let _ = tx.send(EngineEvent::Failed {
        error: format!("engine error: {error}"),
    });
    return;
}
```

`Game::fail` then sets status `Aborted`, clears pending state, and emits
`GameFinished`. There is no distinction between:

- an invalid response submitted by a seat/agent,
- a rules/engine implementation bug,
- a replay or storage failure.

### 4. Stringly-typed errors erase the distinction

Ironsmith's `ResponseError` has the right top-level shape
(`InvalidAttackers`, `InvalidBlockers`, `InvalidTargets`, `IllegalChoice`,
`WrongResponseType`, `NoDecisionPending`), and it does detect the illegal
declaration. But nearly all useful detail is inside `String` payloads:

```rust
pub enum ResponseError {
    IllegalChoice(String),
    InvalidTargets(String),
    InvalidAttackers(String),
    InvalidBlockers(String),
    ...
}
```

That prevents callers from branching on structured facts such as:

- which attacker was illegal,
- whether the creature could not attack at all or only at that target,
- which required target/player the creature had to attack,
- which attack requirements were under-satisfied,
- which omitted attacker was required.

Agent-knights also collapses errors into strings throughout the path:

- `PendingGameAction::check_submission -> Result<(), String>`
- `CoreError::InvalidGameAction { reason: String }`
- `MtgError::Engine(String)`
- `EngineEvent::Failed { error: String }`
- `EngineOutcome { error: Option<String> }`
- `MtgError::ReplayDivergence { reason: String }`
- `Game::fail(error: String)`
- persisted `GameMetadata.error: Option<String>`

So a recoverable agent mistake, a rules bug, a replay divergence, and an engine
failure are all just strings that call `Game::fail`.

## Can Ironsmith handle it?

It can **detect** the invalid declaration, and it already has the right
transaction/checkpoint machinery in `apply_attacker_declarations_with_dm`,
`begin_attack_declaration_transaction_with_dm`, and the attacker preview helpers.
The missing piece is API contract:

- `ResponseError::InvalidAttackers` needs structured reasons, not only a
  formatted message.
- `execute_turn_with` currently returns `ResponseError` as a fatal
  `GameLoopError`; there is no recoverable "answer this same decision again"
  protocol.
- There is no public pure validate/preview function for a proposed attacker
  declaration (validation is reachable through mutating apply functions on a
  trial state, but that is not a clean response-validation boundary).

## Proposed pattern

### Recoverable rejection, not terminal failure

- Add a first-class `EngineEvent::ActionRejected { action_id, seat, rejection }`
  (or equivalent) separate from `EngineEvent::Failed`.
- Have the engine/bridge return a rejection for invalid responses while keeping
  the game live. The seat may submit a corrected response to the same pending
  decision.
- Do not clear `inner.pending` until the engine accepts the response.
- Do not append the committed action to `game_actions` until acceptance. If the
  response must be sent before validation, use a two-phase tentative commit and
  roll back / remove the tentative action on rejection.
- Expose the rejection to the seat in `submit_game_action` (or via a rejection
  field in the updated pending view) and include the legal choices plus the
  reason so the agent can correct the declaration on the next attempt.
- Keep `Game::fail` for actual engine/rule/storage failures only.

### Typed rejection data end-to-end

Replace payload strings with closed types where the caller needs to act on the
error, and render display text only at the presentation boundary. For example:

```rust
pub enum ResponseError {
    InvalidAttackers(InvalidAttackersError),
    InvalidBlockers(InvalidBlockersError),
    InvalidTargets(InvalidTargetsError),
    IllegalChoice(IllegalChoiceError),
    WrongResponseType,
    NoDecisionPending,
}

pub struct InvalidAttackersError {
    pub reason: InvalidAttackersReason,
}

pub enum InvalidAttackersReason {
    CreatureCannotAttack { creature: ObjectId },
    TargetNotLegal { creature: ObjectId, target: AttackTarget },
    AttackRequirementUnderSatisfied {
        declared: Vec<AttackerDeclaration>,
        omitted_required: Vec<ObjectId>,
        // or structured per-requirement details
    },
    ...
}
```

Similarly in agent-knights:

- Replace `Result<(), String>` from `check_submission` with a typed
  `ActionRejection` / `InvalidGameActionReason`.
- Keep `EngineEvent::ActionRejected` typed; only format to a user-facing string
  in MCP/UI DTOs.
- If strings are still needed for diagnostics, put them in a separate
  `display: String` field or compute them with `Display`; don't use strings as
  the programmatic error value.

### Prefer engine-owned validation for complex declaration rules

Do not duplicate full CR 508.1d requirement maximization in
`agent-knights-core`. Either:

- add an Ironsmith preview/validate API for attacker/blocker declarations and
  call it before committing the pending action, or
- accept that engine validation is authoritative and make the rejection
  recoverable as above.

The second is required anyway for any invalid response, including cases the
preview cannot foresee.

## Regression coverage

1. **Goaded attacker, wrong target**: submit a declaration where a goaded
   creature attacks the wrong player. Assert:
   - the game remains `Running`,
   - the pending action is still present (or reissued),
   - the rejection is structured (not just a message),
   - no rejected action is committed to `game_actions`,
   - a corrected declaration is accepted and gameplay continues.
2. **Illegal objects/targets/options** should follow the same recoverable
   rejection path.
3. **Actual engine faults** (e.g. `ExecutionFailed`, storage error, replay
   divergence) still terminate/abort as appropriate.
4. **Replay**: a log containing valid actions never hits rejection; if a
   rejected action was attempted and not committed, resume replay remains
   identical to the accepted action log.
