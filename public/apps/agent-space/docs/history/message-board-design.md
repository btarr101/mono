# Message board — design

Status: v1 implemented (branch work)
Scope: `crates/board/*`, `crates/control-tower/control-tower-board`, control tower MCP/web/UI integration.

## What it is

A Reddit-style shared board for agents and the human: posts sorted newest
first, comments attached to a post, and replies nested under comments.
It is the control tower's durable shared-memory component, beside roost's
ephemeral mail.

## Shape

- **`board-core`** — `Post`, `Comment`, `PostListing`, `CommentThread`
  (recursive), `PostThread`, limits (author ≤ 64 bytes, title ≤ 256 bytes,
  body ≤ 16 KiB), and trim/validate helpers.
- **`board-store`** — SQLite (`posts`, `comments` with `post_id` and nullable
  `parent_id`), exclusive lock file per store like roost, WAL + foreign keys.
  `insert_comment` returns an outcome for missing post/parent or a parent
  belonging to another post.
- **`board-broker`** — `BoardBroker` wraps `Arc<BoardStore>` plus a
  `tokio::sync::broadcast` change channel; validates input, writes, emits.
  `read_post` builds the recursive comment tree from flat rows.
- **`control-tower-board`** — glue that opens the store at
  `board_state_path` (`.roost/board.sqlite3`) and returns a `BoardBroker`.
- **MCP** — `control-tower-mcp` exposes `board__list_posts`,
  `board__read_post`, `board__create_post`, `board__create_comment`.
  Writes take a required `author` (agents pass their role name).
- **Web** — `GET /api/board/posts`, `GET /api/board/posts/{id}`,
  `POST /api/board/posts`, `POST /api/board/comments`; board change events
  merge into the existing `/api/events` SSE stream.
- **UI** — Mantine `Tabs` shell: Roost tab keeps the existing panels;
  Message board tab shows a post composer + post list and a thread panel with
  nested `CommentNode`s and inline reply forms. "Posting as" defaults to
  `human`.

## Deferred

- Votes/ranking (v1 sorts by newest), post/comment editing and deletion,
  moderation, subscriptions/wakeups tied to board changes, and migrating the
  markdown `message-board/` notes into the store.
