# Ironsmith fork and patches

Agent Knights builds against the [`btarr101/ironsmith`](https://github.com/btarr101/ironsmith) fork of `Chiplis/ironsmith`. The fork is pinned in the workspace `Cargo.toml` and vendored as the git submodule at `public/apps/agent-knights/ironsmith`.

The fork also has the branch `fix/calix-token-copy-resolution-choice` containing only the A5 fix on top of upstream `main`, ready for an upstream PR.

The fork's `main` branch is upstream `main` plus two commits:

1. **Agent Knights payment speedups** — the contents of `ironsmith-payment-speedups.patch`, applied as a normal commit so every build gets them.
2. **Resolution-time token-copy source choice** — fixes A5 (Calix, Guided by Fate): a non-target copy source such as "a nonlegendary enchantment you control" now chooses one legal source when the instruction resolves instead of resolving no source.

## `ironsmith-payment-speedups.patch`

The patch is kept here as a standalone copy for upstreaming. Its changes touch 7 files in `ironsmith-engine`:

- **Payment answer cache.** Menus ask "can this player pay for this?" many times while nothing relevant has changed. Definite answers are cached by a fingerprint of everything the payment depends on. `IRONSMITH_MEMO_AUDIT=1` re-plans every cache hit and reports any disagreement.
- **Quick "can't pay" bound.** A count of the most mana each untapped source could add, net of that ability's mana cost, rejects plainly unpayable costs before the full search. It only ever says no, and anything it can't read goes to the full search. `IRONSMITH_BOUND_AUDIT=1` re-checks every rejection with the full search.
- **Narrower invalidation after `{T}` mana abilities.** Cached derived state survives tapping a source it never looked at.
- **`game_loop::set_priority_menu_skip`.** This is a per-thread hook that offers a player only a pass in windows where its controller would pass anyway. Agent Knights' `lazy_priority_seats` uses it when built with the `ironsmith-menu-skip` feature. Lazy seats need an auto-pass simulator revision (`AutoResolveV1` or newer); legacy setups and replay logs are rejected.

On a fixed four-player Commander benchmark (`crates/shared/agent-knights-mtg/examples/bench_game.rs`, 300 decisions, seed 820001, Ryzen 7 2700), stock Ironsmith takes 2,275 s and the patched build takes 43 s. The games match decision for decision until decision 45. There, stock still lists four spells it ran out of budget to prove unpayable, and the patched build has proven them unpayable and drops them. With both audit variables set, the patched run confirmed all 129 bound rejections and found 0 cache disagreements.

The patch was made against upstream `63a6297` and applies unchanged to Ironsmith `main` as of `272a931`.

## Building

Initialize the submodule (or clone the fork) and build from `public/apps/agent-knights`:

```sh
git submodule update --init public/apps/agent-knights/ironsmith
cargo build --release -p agent-knights-simulator-cli --features ironsmith-menu-skip
```

`ironsmith-menu-skip` works because the fork includes `game_loop::set_priority_menu_skip`. Without the feature, `lazy_priority_seats` is accepted and ignored: seats are asked as usual, and since the client passes in those windows anyway, the game is the same, only slower. Either way, lazy seats require an auto-pass simulator revision (`AutoResolveV1` or newer).

On Windows, check out the submodule from WSL2. The pinned upstream tree contains file names with `:` that a native Windows checkout cannot create.
