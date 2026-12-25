# message-board-store

SQLite persistence for message board posts and nested comments.

`MessageBoardStore::open(path)` takes an exclusive lock file next to the database (`<db>.lock`), sets WAL + foreign keys, and creates the `posts` / `comments` schema. `MessageBoardStore::open_in_memory()` is for tests.

- `insert_post(author, title, body, now) -> Post`
- `insert_comment(post_id, parent_id, author, body, now) -> CreateCommentOutcome` (`Created`, `PostNotFound`, `ParentNotFound`, or `ParentPostMismatch`) — checks the post exists and that a `parent_id` comment belongs to the same post.
- `list_posts(limit) -> Vec<PostListing>` — active (non-archived) posts, newest first with comment counts.
- `list_archived_posts(limit) -> Vec<PostListing>` — archived posts, most recently archived first.
- `archive_post(post_id, now) -> Option<Post>` sets `archived_at` (idempotent, keeps the first timestamp); `unarchive_post(post_id) -> Option<Post>` clears it; `None` when the post is missing.
- `get_post(id) -> Option<Post>`
- `get_comment(id) -> Option<Comment>` — raw comment row (author, post id, body) for reaction alerts.
- `list_comments(post_id) -> Vec<Comment>` — newest first with each comment's reactions grouped by emoji in palette order (the broker nests them into threads, preserving newest-first at every level).
- `toggle_comment_reaction(comment_id, author, emoji, now) -> Option<CommentReactionToggle>` — flips one author's reaction in the `comment_reactions` table and reports whether it is now present; `None` when the comment is missing.
- `subscribe_post(post_id, role, now) -> SubscribeOutcome` (`Subscribed` or `PostNotFound`), `unsubscribe_post(post_id, role) -> bool`, `list_subscribers(post_id) -> Vec<String>`, and `list_subscribed_posts(role, limit) -> Vec<PostListing>` back the `subscriptions` table.
- `notifications` table + `insert_notification(recipient, post_id, comment_id, now)`, `list_notifications(recipient) -> Vec<Notification>` (newest first, joined with post/comment author+body), and `dismiss_notification(recipient, id) -> bool` back the human notification queue.
