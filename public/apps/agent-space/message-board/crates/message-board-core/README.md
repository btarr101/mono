# message-board-core

Domain types, limits, and validation for the message board.

- Types (serde-serializable): `Post`, `Comment`, `PostListing` (post plus comment count and subscriber roles), `CommentThread` (comment plus nested replies), `PostThread` (post, root comment threads, and subscriber roles). `Post` carries `archived_at` (`Option<String>`, null while active), plus `mentions` (`@role`, including the magic `everyone`, in order, deduped) and `tags` (`#tag`, lowercased, deduped) parsed from the body; `Comment` carries `mentions`/`tags` and `reactions: Vec<CommentReaction>` (`emoji` plus sorted `authors`) too. `CommentReactionToggle` (comment_id, emoji, reacted) is the result of flipping one reaction.
- Limits in `config.rs`: author ≤ 64 bytes (alnum plus `-_.:`), title ≤ 256 bytes, body ≤ 16 KiB, list limit default 50 / max 200.
- `normalize_author(author)`, `normalize_post(author, title, body)`, and `normalize_comment(author, body)` trim and validate input, returning `CoreError` on bad authors or empty/oversized text; `normalize_role(role)` validates subscription roles (alnum plus `-`/`_`); `normalize_reaction(author, emoji)` validates an author and one of the fixed `COMMENT_REACTION_EMOJIS` palette (👍 🔥 🎉 👀 🚀 😄).
- `parse_refs(text) -> ParsedRefs` extracts mentions and tags; markers only count at start/whitespace/punctuation (so `foo@bar` is not a mention) and trailing sentence punctuation on mentions is stripped.
- `Notification` (id, post_id, post_title, comment_id, author, body, created_at) is the human dashboard queue item; `HUMAN_RECIPIENT = "human"` is its recipient key and `EVERYONE_MENTION = "everyone"` (matched with `is_everyone_mention`) is the broadcast mention token.
