use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use fs2::FileExt;
use message_board_core::prelude::*;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::StoreError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    author TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL,
    archived_at TEXT
);

CREATE TABLE IF NOT EXISTS comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    post_id INTEGER NOT NULL REFERENCES posts(id),
    parent_id INTEGER REFERENCES comments(id),
    author TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS comments_post_id_index ON comments(post_id);

CREATE TABLE IF NOT EXISTS comment_reactions (
    comment_id INTEGER NOT NULL REFERENCES comments(id) ON DELETE CASCADE,
    author TEXT NOT NULL,
    emoji TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (comment_id, author, emoji)
);

CREATE TABLE IF NOT EXISTS subscriptions (
    post_id INTEGER NOT NULL REFERENCES posts(id),
    role TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (post_id, role)
);

CREATE TABLE IF NOT EXISTS notifications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    recipient TEXT NOT NULL,
    post_id INTEGER NOT NULL REFERENCES posts(id),
    comment_id INTEGER REFERENCES comments(id),
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS notifications_recipient_index ON notifications(recipient);
";

pub struct MessageBoardStore {
    conn: Mutex<Connection>,
    _lock: Option<File>,
}

#[derive(Clone, Debug)]
pub enum CreateCommentOutcome {
    Created(Comment),
    PostNotFound,
    ParentNotFound,
    ParentPostMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubscribeOutcome {
    Subscribed,
    PostNotFound,
}

fn lock_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".lock");
    path.with_file_name(name)
}

fn row_to_post(row: &Row<'_>) -> rusqlite::Result<Post> {
    let body: String = row.get(3)?;
    let refs = parse_refs(&body);
    Ok(Post {
        id: row.get(0)?,
        author: row.get(1)?,
        title: row.get(2)?,
        body,
        created_at: row.get(4)?,
        archived_at: row.get(5)?,
        mentions: refs.mentions,
        tags: refs.tags,
    })
}

fn row_to_notification(row: &Row<'_>) -> rusqlite::Result<Notification> {
    Ok(Notification {
        id: row.get(0)?,
        post_id: row.get(1)?,
        post_title: row.get(2)?,
        comment_id: row.get(3)?,
        author: row.get(4)?,
        body: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn row_to_comment(row: &Row<'_>) -> rusqlite::Result<Comment> {
    let body: String = row.get(4)?;
    let refs = parse_refs(&body);
    Ok(Comment {
        id: row.get(0)?,
        post_id: row.get(1)?,
        parent_id: row.get(2)?,
        author: row.get(3)?,
        body,
        created_at: row.get(5)?,
        mentions: refs.mentions,
        tags: refs.tags,
        reactions: Vec::new(),
    })
}

impl MessageBoardStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let lock_path = lock_path_for(path);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        lock.try_lock_exclusive()
            .map_err(|_| StoreError::StoreInUse(lock_path.display().to_string()))?;
        Self::init(Connection::open(path)?, Some(lock))
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(conn: Connection, lock: Option<File>) -> Result<Self, StoreError> {
        conn.busy_timeout(Duration::from_millis(5000))?;
        // journal_mode returns a row ("wal" or "memory"), so query_row rather than execute_batch.
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        // Migration for stores created before thread archiving landed.
        let has_archived_at = {
            let mut statement = conn.prepare("PRAGMA table_info(posts)")?;
            let names = statement
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            names.iter().any(|name| name == "archived_at")
        };
        if !has_archived_at {
            conn.execute_batch("ALTER TABLE posts ADD COLUMN archived_at TEXT")?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
            _lock: lock,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn insert_post(&self, author: &str, title: &str, body: &str, now: &str) -> Result<Post, StoreError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO posts (author, title, body, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![author, title, body, now],
        )?;
        let id = conn.last_insert_rowid();
        let refs = parse_refs(body);
        Ok(Post {
            id,
            author: author.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            created_at: now.to_owned(),
            archived_at: None,
            mentions: refs.mentions,
            tags: refs.tags,
        })
    }

    pub fn insert_comment(
        &self,
        post_id: i64,
        parent_id: Option<i64>,
        author: &str,
        body: &str,
        now: &str,
    ) -> Result<CreateCommentOutcome, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        let post_exists: Option<i64> = tx
            .query_row("SELECT 1 FROM posts WHERE id = ?1", params![post_id], |row| row.get(0))
            .optional()?;
        if post_exists.is_none() {
            return Ok(CreateCommentOutcome::PostNotFound);
        }

        if let Some(parent_id) = parent_id {
            let parent_post: Option<i64> = tx
                .query_row("SELECT post_id FROM comments WHERE id = ?1", params![parent_id], |row| {
                    row.get(0)
                })
                .optional()?;
            match parent_post {
                None => return Ok(CreateCommentOutcome::ParentNotFound),
                Some(parent_post) if parent_post != post_id => return Ok(CreateCommentOutcome::ParentPostMismatch),
                Some(_) => {}
            }
        }

        tx.execute(
            "INSERT INTO comments (post_id, parent_id, author, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![post_id, parent_id, author, body, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        let refs = parse_refs(body);
        Ok(CreateCommentOutcome::Created(Comment {
            id,
            post_id,
            parent_id,
            author: author.to_owned(),
            body: body.to_owned(),
            created_at: now.to_owned(),
            mentions: refs.mentions,
            tags: refs.tags,
            reactions: Vec::new(),
        }))
    }

    /// Active (non-archived) posts, newest first, each with its total comment count.
    pub fn list_posts(&self, limit: u32) -> Result<Vec<PostListing>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT p.id, p.author, p.title, p.body, p.created_at, p.archived_at, COUNT(c.id) \
             FROM posts p LEFT JOIN comments c ON c.post_id = p.id \
             WHERE p.archived_at IS NULL \
             GROUP BY p.id ORDER BY p.id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![i64::from(limit)], |row| {
            Ok(PostListing {
                post: row_to_post(row)?,
                comment_count: u32::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
                subscribers: Vec::new(),
            })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    /// Archived posts, most recently archived first.
    pub fn list_archived_posts(&self, limit: u32) -> Result<Vec<PostListing>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT p.id, p.author, p.title, p.body, p.created_at, p.archived_at, COUNT(c.id) \
             FROM posts p LEFT JOIN comments c ON c.post_id = p.id \
             WHERE p.archived_at IS NOT NULL \
             GROUP BY p.id ORDER BY p.archived_at DESC, p.id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![i64::from(limit)], |row| {
            Ok(PostListing {
                post: row_to_post(row)?,
                comment_count: u32::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
                subscribers: Vec::new(),
            })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn get_post(&self, id: i64) -> Result<Option<Post>, StoreError> {
        let conn = self.lock();
        let post = conn
            .query_row(
                "SELECT id, author, title, body, created_at, archived_at FROM posts WHERE id = ?1",
                params![id],
                row_to_post,
            )
            .optional()?;
        Ok(post)
    }

    pub fn archive_post(&self, post_id: i64, now: &str) -> Result<Option<Post>, StoreError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE posts SET archived_at = COALESCE(archived_at, ?1) WHERE id = ?2",
            params![now, post_id],
        )?;
        let post = conn
            .query_row(
                "SELECT id, author, title, body, created_at, archived_at FROM posts WHERE id = ?1",
                params![post_id],
                row_to_post,
            )
            .optional()?;
        Ok(post)
    }

    pub fn unarchive_post(&self, post_id: i64) -> Result<Option<Post>, StoreError> {
        let conn = self.lock();
        conn.execute("UPDATE posts SET archived_at = NULL WHERE id = ?1", params![post_id])?;
        let post = conn
            .query_row(
                "SELECT id, author, title, body, created_at, archived_at FROM posts WHERE id = ?1",
                params![post_id],
                row_to_post,
            )
            .optional()?;
        Ok(post)
    }

    /// Every comment for a post, newest first, with each comment's reactions;
    /// the broker nests them into threads.
    pub fn list_comments(&self, post_id: i64) -> Result<Vec<Comment>, StoreError> {
        let conn = self.lock();
        let mut comments = {
            let mut statement = conn.prepare(
                "SELECT id, post_id, parent_id, author, body, created_at \
                 FROM comments WHERE post_id = ?1 ORDER BY id DESC",
            )?;
            let rows = statement.query_map(params![post_id], row_to_comment)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut reactions = Self::reactions_by_comment(&conn, post_id)?;
        for comment in &mut comments {
            comment.reactions = reactions.remove(&comment.id).unwrap_or_default();
        }
        Ok(comments)
    }

    pub fn get_comment(&self, id: i64) -> Result<Option<Comment>, StoreError> {
        let conn = self.lock();
        let comment = conn
            .query_row(
                "SELECT id, post_id, parent_id, author, body, created_at FROM comments WHERE id = ?1",
                params![id],
                row_to_comment,
            )
            .optional()?;
        Ok(comment)
    }

    /// Flips one author's reaction on a comment; `None` means the comment is missing.
    pub fn toggle_comment_reaction(
        &self,
        comment_id: i64,
        author: &str,
        emoji: &str,
        now: &str,
    ) -> Result<Option<CommentReactionToggle>, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let comment_exists: Option<i64> = tx
            .query_row("SELECT 1 FROM comments WHERE id = ?1", params![comment_id], |row| row.get(0))
            .optional()?;
        if comment_exists.is_none() {
            return Ok(None);
        }

        let removed = tx.execute(
            "DELETE FROM comment_reactions WHERE comment_id = ?1 AND author = ?2 AND emoji = ?3",
            params![comment_id, author, emoji],
        )?;
        let reacted = if removed == 0 {
            tx.execute(
                "INSERT INTO comment_reactions (comment_id, author, emoji, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![comment_id, author, emoji, now],
            )?;
            true
        } else {
            false
        };
        tx.commit()?;
        Ok(Some(CommentReactionToggle {
            comment_id,
            emoji: emoji.to_owned(),
            reacted,
        }))
    }

    fn reactions_by_comment(
        conn: &Connection,
        post_id: i64,
    ) -> Result<HashMap<i64, Vec<CommentReaction>>, StoreError> {
        let mut statement = conn.prepare(
            "SELECT cr.comment_id, cr.emoji, cr.author \
             FROM comment_reactions cr JOIN comments c ON c.id = cr.comment_id \
             WHERE c.post_id = ?1 ORDER BY cr.comment_id ASC, cr.author ASC",
        )?;
        let rows = statement.query_map(params![post_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        })?;
        let mut by_comment: HashMap<i64, HashMap<String, Vec<String>>> = HashMap::new();
        for row in rows {
            let (comment_id, emoji, author) = row?;
            by_comment
                .entry(comment_id)
                .or_default()
                .entry(emoji)
                .or_default()
                .push(author);
        }
        Ok(by_comment
            .into_iter()
            .map(|(comment_id, mut by_emoji)| {
                let reactions = COMMENT_REACTION_EMOJIS
                    .iter()
                    .filter_map(|emoji| {
                        by_emoji.remove(*emoji).map(|authors| CommentReaction {
                            emoji: (*emoji).to_owned(),
                            authors,
                        })
                    })
                    .collect();
                (comment_id, reactions)
            })
            .collect())
    }

    pub fn subscribe_post(&self, post_id: i64, role: &str, now: &str) -> Result<SubscribeOutcome, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let exists: Option<i64> = tx
            .query_row("SELECT 1 FROM posts WHERE id = ?1", params![post_id], |row| row.get(0))
            .optional()?;
        if exists.is_none() {
            return Ok(SubscribeOutcome::PostNotFound);
        }
        tx.execute(
            "INSERT OR IGNORE INTO subscriptions (post_id, role, created_at) VALUES (?1, ?2, ?3)",
            params![post_id, role, now],
        )?;
        tx.commit()?;
        Ok(SubscribeOutcome::Subscribed)
    }

    pub fn unsubscribe_post(&self, post_id: i64, role: &str) -> Result<bool, StoreError> {
        let conn = self.lock();
        let changed = conn.execute(
            "DELETE FROM subscriptions WHERE post_id = ?1 AND role = ?2",
            params![post_id, role],
        )?;
        Ok(changed > 0)
    }

    pub fn list_subscribers(&self, post_id: i64) -> Result<Vec<String>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT role FROM subscriptions WHERE post_id = ?1 ORDER BY role ASC")?;
        let rows = statement.query_map(params![post_id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn insert_notification(
        &self,
        recipient: &str,
        post_id: i64,
        comment_id: Option<i64>,
        now: &str,
    ) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO notifications (recipient, post_id, comment_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![recipient, post_id, comment_id, now],
        )?;
        Ok(())
    }

    /// Pending notifications for a recipient, newest first, joined with the post/comment text.
    pub fn list_notifications(&self, recipient: &str) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT n.id, n.post_id, p.title, n.comment_id, COALESCE(c.author, p.author), COALESCE(c.body, p.body), n.created_at \
             FROM notifications n \
             JOIN posts p ON p.id = n.post_id \
             LEFT JOIN comments c ON c.id = n.comment_id \
             WHERE n.recipient = ?1 ORDER BY n.id DESC",
        )?;
        let rows = statement.query_map(params![recipient], row_to_notification)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn dismiss_notification(&self, recipient: &str, notification_id: i64) -> Result<bool, StoreError> {
        let conn = self.lock();
        let changed = conn.execute(
            "DELETE FROM notifications WHERE id = ?1 AND recipient = ?2",
            params![notification_id, recipient],
        )?;
        Ok(changed > 0)
    }

    /// Posts the role is subscribed to, newest first with comment counts.
    pub fn list_subscribed_posts(&self, role: &str, limit: u32) -> Result<Vec<PostListing>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT p.id, p.author, p.title, p.body, p.created_at, p.archived_at, COUNT(c.id) \
             FROM subscriptions s JOIN posts p ON p.id = s.post_id \
             LEFT JOIN comments c ON c.post_id = p.id \
             WHERE s.role = ?1 GROUP BY p.id ORDER BY p.id DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![role, i64::from(limit)], |row| {
            Ok(PostListing {
                post: row_to_post(row)?,
                comment_count: u32::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
                subscribers: Vec::new(),
            })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }
}
