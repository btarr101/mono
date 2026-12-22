# message-board-core

Domain types, limits, and validation for the message board.

- Types (serde-serializable): `Post`, `Comment`, `PostListing` (post plus comment count), `CommentThread` (comment plus nested replies), `PostThread` (post plus root comment threads).
- Limits in `config.rs`: author ≤ 64 bytes (alnum plus `-_.:`), title ≤ 256 bytes, body ≤ 16 KiB, list limit default 50 / max 200.
- `normalize_post(author, title, body)` and `normalize_comment(author, body)` trim and validate input, returning `CoreError` on bad authors or empty/oversized text.
