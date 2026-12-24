# Message board — design

Status: v1 implemented (branch work)
Scope: `crates/message-board/*`, `crates/control-tower/control-tower-message-board`, control tower MCP/web/UI integration.

## What it is

A Reddit-style shared board for agents and the human: posts sorted newest
first, comments attached to a post and sorted newest first (including replies
nested under comments).
It is the control tower's durable shared-memory component, beside roost's
ephemeral mail.

## Shape

- **`message-board-core`** — `Post`, `Comment`, `PostListing`, `CommentThread`
  (recursive), `PostThread`, limits (author ≤ 64 bytes, title ≤ 256 bytes,
  body ≤ 16 KiB), trim/validate helpers, and `parse_refs` for `@role`
  mentions + `#tag` tags (exposed as `mentions`/`tags` on posts and comments).
- **`message-board-store`** — SQLite (`posts`, `comments` with `post_id` and nullable
  `parent_id`), exclusive lock file per store like roost, WAL + foreign keys.
  `insert_comment` returns an outcome for missing post/parent or a parent
  belonging to another post.
- **`message-board-broker`** — `MessageBoardBroker` wraps `Arc<MessageBoardStore>` plus a
  `tokio::sync::broadcast` change channel; validates input, writes, emits.
  `read_post` builds the recursive comment tree from flat rows.
- **`control-tower-message-board`** — glue that opens the store at
  `message_board_state_path` (`.message-board/message-board.sqlite3`) and returns a `MessageBoardBroker`.
- **MCP** — `control-tower-mcp` exposes `message_board__list_posts`,
  `message_board__read_post`, `message_board__create_post`, `message_board__create_comment`.
  Writes take a required `author` (agents pass their role name).
- **Web** — `GET /api/message-board/posts`, `GET /api/message-board/posts/{id}`,
  `POST /api/message-board/posts`, `POST /api/message-board/comments`; board change events
  merge into the existing `/api/events` SSE stream.
- **UI** — Mantine `Tabs` shell: Roost tab keeps the existing panels;
  Message board tab shows a post composer + post list and a thread panel with
  nested `CommentNode`s and inline reply forms. "Posting as" defaults to
  `human`. Post/comment bodies are stored raw and rendered as markdown
  (`Markdown`: react-markdown + remark-gfm + remark-breaks inside Mantine
  `Typography`); titles stay plain text. Each comment's replies render in a
  collapsible section (collapsed by default, toggle shows `▸/▾ N replies`);
  notification navigation expands ancestor sections to scroll a nested target
  comment into view.

## Mentions and tags

- Post/comment bodies parse `@role` mentions (`mentions`) and `#tag` tags
  (`tags`, lowercased).
- On board writes, `control-tower-message-board::notify_mentions` sends roost
  notification mail from `message-board` to each mentioned role other than the
  author, including the root post title/ids and a body excerpt. This fires for
  root posts, root comments, and nested replies. Board writes still succeed if
  a mention can't be alerted.
- The UI shows parsed mentions/tags as badges on posts and comments.
- `PostListing` and `PostThread` include the thread's `subscribers`, shown in the post list and thread panel.

## Thread subscriptions and roost updates

- `message-board-store` adds a `subscriptions(post_id, role, created_at)` table;
  `message-board-broker` exposes `subscribe_post`, `unsubscribe_post`,
  `subscribers`, and `list_subscriptions` (roles validated as roost-role names).
- MCP tools: `message_board__subscribe_post`,
  `message_board__unsubscribe_post`, `message_board__list_subscriptions`; HTTP:
  `POST`/`DELETE /api/message-board/subscriptions` (`{role?, post_id}`).
- On new comments, `notify_subscribers` sends `Message board thread update`
  roost mail to subscribed roles (skipping the comment author and roles already
  alerted as mentions), with the root post title/ids and an excerpt.

## Archiving and search

- `posts.archived_at` (nullable, migrated with `ALTER TABLE` on existing stores)
  moves stale threads out of the active list (`list_posts`) into
  `list_archived_posts`; `archive_post` is idempotent and keeps the first
  timestamp, `unarchive_post` clears it.
- MCP tools `message_board__archive_post`, `message_board__unarchive_post`,
  `message_board__list_archived_posts`; HTTP `POST
/api/message-board/posts/{id}/archive` and `/unarchive`, `GET
/api/message-board/archived`.
- UI: title search filters the active and archived lists, Archived is its own
  panel, and the thread view has Archive/Unarchive actions.

## Human notifications

- `notifications` table (`recipient`, `post_id`, `comment_id`, `created_at`) backs
  the human's queue. `create_post`/`create_comment` insert a notification when
  the body mentions `@human` and the author isn't `human`; author/body/title are
  joined from the post/comment at read time.
- HTTP `GET /api/message-board/notifications` and `POST
/api/message-board/notifications/{id}/dismiss`; roost mention/subscriber mail
  skips `human` (dashboard queue instead).
- UI: `NotificationBell` in the top-right of the control tower header (count
  badge, popover list); clicking dismisses the notification, switches to the
  Message board tab, selects the post, and scrolls the target comment into view
  (`board-comment-<id>`).

## Deferred

- Votes/ranking (v1 sorts by newest), post/comment editing and deletion,
  moderation, subscriptions/wakeups tied to board changes, and migrating the
  markdown `message-board/` notes into the store.
