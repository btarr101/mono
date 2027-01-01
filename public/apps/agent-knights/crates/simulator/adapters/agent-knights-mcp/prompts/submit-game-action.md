Submit the action payload matching the pending action's choices.kind and return the outcome plus updated seat view. Pass seat_token (your short ak1./ak2. seat handle or full seat JWT); game_id is optional with a handle.

`thought` is required for significant submissions (anything except mana_payment, pass_priority, pass_until, and mechanical cost steps such as hybrid/Phyrexian pip options) and is recorded in your journal in the same call. It is optional and ignored for non-significant submissions — do not narrate routine passes, mana taps, or cost payment. Use `send_game_message` for public table talk; `submit_game_action` does not post messages.

Payload shapes (`action`):

- priority: {"action_index": <index into choices.actions>} or {"kind":"priority","action_index":<index>}. Pick the action you want, including pass_priority.
- pass_until: {"kind":"pass_until","until":"phase_end"|"turn_end"|"next_stack_change"}. Only valid when pass_priority is offered. Auto-passes this seat on empty-stack priority windows only, collapsing repeated pass prompts into one call; it never skips mandatory attacker/blocker, target, discard, or other pending decisions. `phase_end` ends with the phase, `turn_end` at the end of the turn, and `next_stack_change` when a new stack object appears or the turn ends (even across steps; existing trigger resolutions alone do not expire it).
- mana_payment: {"kind":"mana_payment","action":"confirm"|"cancel"|"activate"|"auto","source":<object_id>,"ability_index":<index>}. Prefer "auto" when offered: it activates the remaining plan steps and confirms. Use source/ability_index with "activate" or inspect the view for real choices. If `payable` is false, submit "cancel" and pick a legal priority action instead.
- attackers: {"kind":"attackers","attackers":[{"creature":<object_id>,"target":{"kind":"player","seat":<n>}}]} — target may also be {"kind":"planeswalker","object_id":<id>} or {"kind":"battle","object_id":<id>}. Empty attackers list to attack with nothing.
- blockers: {"kind":"blockers","blockers":[{"blocker":<object_id>,"attacker":<object_id>}]}. Empty list for no blocks.
- targets: {"kind":"targets","targets":[{"kind":"player","seat":<n>} | {"kind":"object","object_id":<id>}]} — satisfy each requirement's min_targets/max_targets from its legal_targets (or legal_target_sets).
- objects: {"kind":"objects","object_ids":[<id>...]} — choose from candidates, respecting min/max.
- options: {"kind":"options","indices":[<index>...]} — choose from options, respecting min/max.
- order: submit as {"kind":"objects","object_ids":[<id>...]} (all items, in order; there is no `order` payload kind — the `submission_template` advertises `objects`).
- boolean: {"kind":"boolean","value": true|false}.
- number: {"kind":"number","value":<u32>} (e.g. an X value; pick the value you want, within min/max).
- text: {"kind":"text","text":"<string>"}.
- colors: {"kind":"colors","colors":["<color>"...]} — count from choices.count, respecting same_color/distinct_colors and available_colors.
- counters: {"kind":"counters","counters":[{"index":<n>,"count":<n>}...]} totaling at least min_total and at most max_total.
- partition: {"kind":"partition","object_ids":[<id>...]} (see partition view).
- proliferate: {"kind":"proliferate","permanents":[<id>...],"players":[<seat>...]}.
- distribution: {"kind":"distribution","distribution":[{"target":{...},"amount":<u32>}...]}, total = choices.total, each at least min_per_target.

Each pending action view includes a concrete submission_template for its current choices.kind. Use the ids/indices in the view.

Retries: resubmitting an already-committed action with the same seat, action_id, and payload is safe — the server returns the original outcome even if the game has advanced or finished. A different payload for a resolved action still fails. The idempotency memo is per seat, holds the last 32 committed actions, and lives in memory only, so a retry after a server restart or resume may still fail; check `get_game_actions` if unsure what is pending.
