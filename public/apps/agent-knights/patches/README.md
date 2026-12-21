# Ironsmith patches

Agent Knights builds against the Ironsmith revision pinned in the workspace `Cargo.toml`. A normal build uses that revision unchanged. The patch here is optional. It speeds up the engine a lot, but it only applies to a local Ironsmith checkout, so you have to opt in.

## `ironsmith-payment-speedups.patch`

This patch touches 7 files in `ironsmith-engine`:

- **Payment answer cache.** Menus ask "can this player pay for this?" many times while nothing relevant has changed. Definite answers are cached by a fingerprint of everything the payment depends on. `IRONSMITH_MEMO_AUDIT=1` re-plans every cache hit and reports any disagreement.
- **Quick "can't pay" bound.** A count of the most mana each untapped source could add, net of that ability's mana cost, rejects plainly unpayable costs before the full search. It only ever says no, and anything it can't read goes to the full search. `IRONSMITH_BOUND_AUDIT=1` re-checks every rejection with the full search.
- **Narrower invalidation after `{T}` mana abilities.** Cached derived state survives tapping a source it never looked at.
- **`game_loop::set_priority_menu_skip`.** This is a per-thread hook that offers a player only a pass in windows where its controller would pass anyway. Agent Knights' `lazy_priority_seats` uses it when built with the `ironsmith-menu-skip` feature. Lazy seats need an auto-pass simulator revision (`AutoResolveV1` or newer); legacy setups and replay logs are rejected.

On a fixed four-player Commander benchmark (`crates/shared/agent-knights-mtg/examples/bench_game.rs`, 300 decisions, seed 820001, Ryzen 7 2700), stock Ironsmith takes 2,275 s and the patched build takes 43 s. The games match decision for decision until decision 45. There, stock still lists four spells it ran out of budget to prove unpayable, and the patched build has proven them unpayable and drops them. With both audit variables set, the patched run confirmed all 129 bound rejections and found 0 cache disagreements.

The patch was made against the pinned revision (`63a6297`). It also applies unchanged to Ironsmith `main` as of `0dbe06e`.

## Building with the patch

1. Check out the pinned Ironsmith revision next to this repository and apply the patch:

   ```sh
   git clone https://github.com/Chiplis/ironsmith.git
   git -C ironsmith checkout 63a6297fb717e5f2516fe165aa4188d402482c3a
   git -C ironsmith apply /path/to/agent-knights/patches/ironsmith-payment-speedups.patch
   ```

   On Windows the checkout fails: the pinned revision has a few file names with `:` (for example `legacy_readings.rs:674:38`) that Windows can't create. Export the tree with `git -c core.protectNTFS=false archive 63a6297fb717e5f2516fe165aa4188d402482c3a`, skip those files when unpacking, and apply the patch to the export. The build doesn't need them.

2. Write a config file, for example `ironsmith-local.toml`, that points the three Ironsmith crates at that checkout. Absolute paths are safest:

   ```toml
   [patch."https://github.com/Chiplis/ironsmith.git"]
   ironsmith-runtime = { path = "/abs/path/ironsmith/crates/ironsmith-runtime" }
   ironsmith-card-source = { path = "/abs/path/ironsmith/crates/ironsmith-card-source" }
   ironsmith-registry = { path = "/abs/path/ironsmith/crates/ironsmith-registry" }
   ```

3. Build with that config. Add the feature as well if you want `lazy_priority_seats` to skip menus:

   ```sh
   cargo build --release -p agent-knights-simulator-cli --config ironsmith-local.toml --features ironsmith-menu-skip
   ```

The override rewrites `Cargo.lock` locally to drop the git source of the Ironsmith crates. Don't commit that change.

Without the feature, `lazy_priority_seats` is accepted and ignored. Seats are asked as usual, and since the client passes in those windows anyway, the game is the same, only slower. Enabling the feature against stock Ironsmith fails to compile, because the hook is missing. Either way, lazy seats require an auto-pass simulator revision (`AutoResolveV1` or newer).
