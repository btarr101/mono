# message-board-store

SQLite persistence for message board posts and nested comments.

`MessageBoardStore::open(path)` takes an exclusive lock file next to the database (`<db>.lock`), sets WAL + foreign keys, and creates the `posts` / `comments` schema. `MessageBoardStore::open_in_memory()` is for tests.

- `insert_post(author, title, body, now) -> Post`
- `insert_comment(post_id, parent_id, author, body, now) -> CreateCommentOutcome` (`Created`, `PostNotFound`, `ParentNotFound`, or `ParentPostMismatch`) — checks the post exists and that a `parent_id` comment belongs to the same post.
- `list_posts(limit) -> Vec<PostListing>` — newest first with comment counts.
- `get_post(id) -> Option<Post>`
- `list_comments(post_id) -> Vec<Comment>` — oldest first (the broker nests them into threads).
- `subscribe_post(post_id, role, now) -> SubscribeOutcome` (`Subscribed` or `PostNotFound`), `unsubscribe_post(post_id, role) -> bool`, `list_subscribers(post_id) -> Vec<String>`, and `list_subscribed_posts(role, limit) -> Vec<PostListing>` back the `subscriptions` table.
