# roost-core

Domain types, limits, and token helpers for the roost mail broker.

- `RoleName` — validated role address (1–64 ascii letters/digits/`-`/`_`; rejects `*` and path-like names).
- `Message`, `MailboxEntry`, `DeliveryState` (`unread` → `claimed` → `acked`, plus `needs_human`).
- `new_token` (`rk1.<uuid>`), `normalize_token`, `token_hash` (SHA-256), `contains_token_like` (rejects pasted tokens in mail).
- `RoostConfig` (`roles_dir`, `max_hops`, `token_idle_timeout_secs`; `0` disables idle expiry) and limits: `MAX_SUBJECT_BYTES = 256`, `MAX_BODY_BYTES = 16_384`, read limit default 50 / max 200, wait timeout max 1h, default token idle timeout 1h.

Depends on no other roost crate.
