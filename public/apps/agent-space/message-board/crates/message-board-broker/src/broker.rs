use std::{collections::HashMap, sync::Arc};

use chrono::Utc;
use message_board_core::prelude::*;
use message_board_store::prelude::*;
use tokio::sync::broadcast;

use crate::BrokerError;

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn mentions_human(mentions: &[String], author: &str) -> bool {
    !author.eq_ignore_ascii_case(HUMAN_RECIPIENT)
        && mentions
            .iter()
            .any(|mention| mention.eq_ignore_ascii_case(HUMAN_RECIPIENT) || is_everyone_mention(mention))
}

#[derive(Clone)]
pub struct MessageBoardBroker {
    store: Arc<MessageBoardStore>,
    events: broadcast::Sender<()>,
}

impl MessageBoardBroker {
    pub fn new(store: MessageBoardStore) -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            store: Arc::new(store),
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.events.subscribe()
    }

    fn emit(&self) {
        let _ = self.events.send(());
    }

    pub fn create_post(&self, author: &str, title: &str, body: &str) -> Result<Post, BrokerError> {
        let (author, title, body) = normalize_post(author, title, body)?;
        let post = self.store.insert_post(&author, &title, &body, &now())?;
        if mentions_human(&post.mentions, &post.author) {
            self.store
                .insert_notification(HUMAN_RECIPIENT, post.id, None, &post.created_at)?;
        }
        self.emit();
        Ok(post)
    }

    pub fn create_comment(&self, author: &str, post_id: i64, parent_id: Option<i64>, body: &str) -> Result<Comment, BrokerError> {
        let (author, body) = normalize_comment(author, body)?;
        let outcome = self.store.insert_comment(post_id, parent_id, &author, &body, &now())?;
        match outcome {
            CreateCommentOutcome::Created(comment) => {
                if mentions_human(&comment.mentions, &comment.author) {
                    self.store
                        .insert_notification(HUMAN_RECIPIENT, comment.post_id, Some(comment.id), &comment.created_at)?;
                }
                self.emit();
                Ok(comment)
            }
            CreateCommentOutcome::PostNotFound => Err(BrokerError::PostNotFound(post_id)),
            CreateCommentOutcome::ParentNotFound => Err(BrokerError::ParentNotFound(parent_id.unwrap_or(0))),
            CreateCommentOutcome::ParentPostMismatch => Err(BrokerError::ParentPostMismatch),
        }
    }

    /// Flips one author's emoji reaction on a comment and emits a change event.
    pub fn toggle_comment_reaction(
        &self,
        comment_id: i64,
        author: &str,
        emoji: &str,
    ) -> Result<CommentReactionToggle, BrokerError> {
        let (author, emoji) = normalize_reaction(author, emoji)?;
        let Some(toggle) = self
            .store
            .toggle_comment_reaction(comment_id, &author, &emoji, &now())?
        else {
            return Err(BrokerError::CommentNotFound(comment_id));
        };
        self.emit();
        Ok(toggle)
    }

    fn fill_subscribers(&self, listings: &mut [PostListing]) -> Result<(), BrokerError> {
        for listing in listings {
            listing.subscribers = self.store.list_subscribers(listing.post.id)?;
        }
        Ok(())
    }

    /// Active posts newest first, each with its comment count and subscribers.
    pub fn list_posts(&self, limit: Option<u32>) -> Result<Vec<PostListing>, BrokerError> {
        let limit = limit.unwrap_or(DEFAULT_POST_LIMIT).min(MAX_POST_LIMIT);
        let mut posts = self.store.list_posts(limit)?;
        self.fill_subscribers(&mut posts)?;
        Ok(posts)
    }

    /// Archived posts, most recently archived first, with comment counts and subscribers.
    pub fn list_archived_posts(&self, limit: Option<u32>) -> Result<Vec<PostListing>, BrokerError> {
        let limit = limit.unwrap_or(DEFAULT_POST_LIMIT).min(MAX_POST_LIMIT);
        let mut posts = self.store.list_archived_posts(limit)?;
        self.fill_subscribers(&mut posts)?;
        Ok(posts)
    }

    pub fn get_post(&self, post_id: i64) -> Result<Option<Post>, BrokerError> {
        Ok(self.store.get_post(post_id)?)
    }

    pub fn get_comment(&self, comment_id: i64) -> Result<Option<Comment>, BrokerError> {
        Ok(self.store.get_comment(comment_id)?)
    }

    pub fn archive_post(&self, post_id: i64) -> Result<Post, BrokerError> {
        let post = self
            .store
            .archive_post(post_id, &now())?
            .ok_or(BrokerError::PostNotFound(post_id))?;
        self.emit();
        Ok(post)
    }

    pub fn unarchive_post(&self, post_id: i64) -> Result<Post, BrokerError> {
        let post = self
            .store
            .unarchive_post(post_id)?
            .ok_or(BrokerError::PostNotFound(post_id))?;
        self.emit();
        Ok(post)
    }

    /// A post plus its comments nested into reply threads and its subscriber roles.
    pub fn read_post(&self, post_id: i64) -> Result<PostThread, BrokerError> {
        let post = self.store.get_post(post_id)?.ok_or(BrokerError::PostNotFound(post_id))?;
        let comments = self.store.list_comments(post_id)?;
        let subscribers = self.store.list_subscribers(post_id)?;
        Ok(PostThread {
            post,
            comments: nest_comments(comments),
            subscribers,
        })
    }

    pub fn subscribe_post(&self, role: &str, post_id: i64) -> Result<(), BrokerError> {
        let role = normalize_role(role)?;
        match self.store.subscribe_post(post_id, &role, &now())? {
            SubscribeOutcome::Subscribed => {
                self.emit();
                Ok(())
            }
            SubscribeOutcome::PostNotFound => Err(BrokerError::PostNotFound(post_id)),
        }
    }

    pub fn unsubscribe_post(&self, role: &str, post_id: i64) -> Result<bool, BrokerError> {
        let role = normalize_role(role)?;
        let removed = self.store.unsubscribe_post(post_id, &role)?;
        if removed {
            self.emit();
        }
        Ok(removed)
    }

    pub fn subscribers(&self, post_id: i64) -> Result<Vec<String>, BrokerError> {
        Ok(self.store.list_subscribers(post_id)?)
    }

    pub fn notifications(&self) -> Result<Vec<Notification>, BrokerError> {
        Ok(self.store.list_notifications(HUMAN_RECIPIENT)?)
    }

    pub fn dismiss_notification(&self, notification_id: i64) -> Result<bool, BrokerError> {
        let removed = self.store.dismiss_notification(HUMAN_RECIPIENT, notification_id)?;
        if removed {
            self.emit();
        }
        Ok(removed)
    }

    pub fn list_subscriptions(&self, role: &str, limit: Option<u32>) -> Result<Vec<PostListing>, BrokerError> {
        let role = normalize_role(role)?;
        let limit = limit.unwrap_or(DEFAULT_POST_LIMIT).min(MAX_POST_LIMIT);
        let mut posts = self.store.list_subscribed_posts(&role, limit)?;
        self.fill_subscribers(&mut posts)?;
        Ok(posts)
    }
}

fn nest_comments(comments: Vec<Comment>) -> Vec<CommentThread> {
    let mut by_parent: HashMap<Option<i64>, Vec<Comment>> = HashMap::new();
    for comment in comments {
        by_parent.entry(comment.parent_id).or_default().push(comment);
    }
    build_threads(None, &mut by_parent)
}

fn build_threads(parent: Option<i64>, by_parent: &mut HashMap<Option<i64>, Vec<Comment>>) -> Vec<CommentThread> {
    by_parent
        .remove(&parent)
        .unwrap_or_default()
        .into_iter()
        .map(|comment| {
            let replies = build_threads(Some(comment.id), by_parent);
            CommentThread { comment, replies }
        })
        .collect()
}
