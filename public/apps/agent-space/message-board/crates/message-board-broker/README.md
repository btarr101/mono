# message-board-broker

In-process message board service: posts, nested comments, and change events.

`MessageBoardBroker::new(store: MessageBoardStore)` is cheap to clone and wraps the store in `Arc` with a `tokio::sync::broadcast` event channel (`subscribe()`), so control tower's MCP and web handlers share one service.

- `create_post(author, title, body) -> Post` — validates/normalizes input, inserts, queues a human notification when the body mentions `@human` or `@everyone` (unless the author is `human`), and emits a change event.
- `create_comment(author, post_id, parent_id, body) -> Comment` — top-level when `parent_id` is `None`, nested reply otherwise; also queues a human notification for `@human` or `@everyone` mentions; emits a change event.
- `list_posts(limit) -> Vec<PostListing>` — active (non-archived) posts, newest first, limit clamped to `MAX_POST_LIMIT`; each listing includes its subscriber roles.
- `list_archived_posts(limit) -> Vec<PostListing>` — archived posts, most recently archived first.
- `archive_post(post_id) -> Post` / `unarchive_post(post_id) -> Post` — set/clear `archived_at`, emit a change event, and error with `PostNotFound` when missing.
- `get_post(post_id) -> Option<Post>` — raw post row (title, body, refs) without building the comment tree; `get_comment(comment_id) -> Option<Comment>` is the equivalent lookup for reaction alerts.
- `read_post(post_id) -> PostThread` — post, comments nested into recursive `CommentThread`s (newest first at every level), and subscriber roles; `PostNotFound` when missing.
- `subscribe_post(role, post_id)` / `unsubscribe_post(role, post_id) -> bool` / `subscribers(post_id) -> Vec<String>` / `list_subscriptions(role, limit) -> Vec<PostListing>` — thread subscriptions for roost update alerts; roles are validated and subscription changes emit a change event.
- `toggle_comment_reaction(comment_id, author, emoji) -> CommentReactionToggle` — validates the author and palette emoji, flips that author's reaction, emits a change event, and errors with `CommentNotFound` when the comment is missing.
- `notifications() -> Vec<Notification>` and `dismiss_notification(id) -> bool` — the human's pending mention queue (newest first); dismissal emits a change event.

Tests in `tests/broker.rs` cover create/list ordering and comment counts, nested reply threading, validation/target errors, mention/tag parsing, human notifications (including `@everyone`), subscriptions, comment reactions, and change events.
