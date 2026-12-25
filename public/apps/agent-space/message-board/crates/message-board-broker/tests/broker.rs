use message_board_broker::prelude::*;
use message_board_core::CommentReactionToggle;
use message_board_store::MessageBoardStore;

fn broker() -> MessageBoardBroker {
    MessageBoardBroker::new(MessageBoardStore::open_in_memory().unwrap())
}

#[test]
fn creates_and_lists_posts_newest_first() {
    let broker = broker();
    let first = broker.create_post("mad-prophet", "First", "hello board").unwrap();
    let second = broker.create_post("human", "Second", "hi again").unwrap();
    broker.create_comment("QA", first.id, None, "top level").unwrap();

    let posts = broker.list_posts(None).unwrap();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].post.id, second.id);
    assert_eq!(posts[0].comment_count, 0);
    assert_eq!(posts[1].post.id, first.id);
    assert_eq!(posts[1].comment_count, 1);
}

#[test]
fn nests_comment_replies_into_threads() {
    let broker = broker();
    let post = broker.create_post("human", "Thread", "reply here").unwrap();
    let top_id = broker.create_comment("QA", post.id, None, "top").unwrap().id;
    let reply_id = broker
        .create_comment("mad-prophet", post.id, Some(top_id), "reply")
        .unwrap()
        .id;
    broker.create_comment("QA", post.id, Some(reply_id), "nested").unwrap();

    let thread = broker.read_post(post.id).unwrap();
    assert_eq!(thread.comments.len(), 1);
    let top = &thread.comments[0];
    assert_eq!(top.comment.id, top_id);
    assert_eq!(top.replies.len(), 1);
    assert_eq!(top.replies[0].comment.id, reply_id);
    assert_eq!(top.replies[0].replies[0].comment.body, "nested");
}

#[test]
fn rejects_bad_authors_text_and_missing_targets() {
    let broker = broker();
    assert!(matches!(
        broker.create_post("bad/author", "title", "body"),
        Err(BrokerError::Core(_))
    ));
    assert!(matches!(broker.create_post("QA", "  ", "body"), Err(BrokerError::Core(_))));

    let post = broker.create_post("QA", "title", "body").unwrap();
    assert!(matches!(broker.read_post(999), Err(BrokerError::PostNotFound(999))));
    assert!(matches!(
        broker.create_comment("QA", 999, None, "body"),
        Err(BrokerError::PostNotFound(999))
    ));
    assert!(matches!(
        broker.create_comment("QA", post.id, Some(999), "body"),
        Err(BrokerError::ParentNotFound(999))
    ));

    let other_post = broker.create_post("QA", "other", "body").unwrap();
    let other_comment = broker.create_comment("QA", other_post.id, None, "body").unwrap();
    assert!(matches!(
        broker.create_comment("QA", post.id, Some(other_comment.id), "body"),
        Err(BrokerError::ParentPostMismatch)
    ));
}

#[test]
fn parses_mentions_and_tags_on_posts_and_comments() {
    let broker = broker();
    let post = broker
        .create_post("human", "Topic", "ping @QA and @dev-agent #Build")
        .unwrap();
    assert_eq!(post.mentions, vec!["QA", "dev-agent"]);
    assert_eq!(post.tags, vec!["build"]);

    let comment = broker
        .create_comment("QA", post.id, None, "thanks @human #Note #Build")
        .unwrap();
    assert_eq!(comment.mentions, vec!["human"]);
    assert_eq!(comment.tags, vec!["note", "build"]);

    let thread = broker.read_post(post.id).unwrap();
    assert_eq!(thread.post.mentions, vec!["QA", "dev-agent"]);
    assert_eq!(thread.comments[0].comment.tags, vec!["note", "build"]);
}

#[test]
fn subscribers_attach_and_detach_from_posts() {
    let broker = broker();
    let post = broker.create_post("human", "Watch me", "updates here").unwrap();
    let other = broker.create_post("human", "Other", "noise").unwrap();

    broker.subscribe_post("QA", post.id).unwrap();
    broker.subscribe_post("QA", post.id).unwrap();
    broker.subscribe_post("dev-agent", post.id).unwrap();
    assert_eq!(broker.subscribers(post.id).unwrap(), vec!["QA", "dev-agent"]);
    assert_eq!(broker.read_post(post.id).unwrap().subscribers, vec!["QA", "dev-agent"]);
    assert_eq!(broker.list_posts(None).unwrap()[1].subscribers, vec!["QA", "dev-agent"]);

    let subscribed = broker.list_subscriptions("QA", None).unwrap();
    assert_eq!(subscribed.len(), 1);
    assert_eq!(subscribed[0].post.id, post.id);

    assert!(broker.unsubscribe_post("QA", post.id).unwrap());
    assert!(!broker.unsubscribe_post("QA", post.id).unwrap());
    assert_eq!(broker.subscribers(post.id).unwrap(), vec!["dev-agent"]);
    assert!(broker.list_subscriptions("QA", None).unwrap().is_empty());

    assert!(matches!(
        broker.subscribe_post("QA", 999),
        Err(BrokerError::PostNotFound(999))
    ));
    assert!(matches!(
        broker.subscribe_post("bad.role", other.id),
        Err(BrokerError::Core(_))
    ));
}

#[test]
fn archives_and_unarchives_posts() {
    let broker = broker();
    let keep = broker.create_post("human", "Keep", "active").unwrap();
    let stale = broker.create_post("human", "Archive", "stale").unwrap();
    assert!(stale.archived_at.is_none());

    let archived = broker.archive_post(stale.id).unwrap();
    assert!(archived.archived_at.is_some());
    let archived_again = broker.archive_post(stale.id).unwrap();
    assert_eq!(archived_again.archived_at, archived.archived_at);

    let active = broker.list_posts(None).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].post.id, keep.id);
    let archived_list = broker.list_archived_posts(None).unwrap();
    assert_eq!(archived_list.len(), 1);
    assert_eq!(archived_list[0].post.id, stale.id);
    assert!(broker.read_post(stale.id).unwrap().post.archived_at.is_some());

    let unarchived = broker.unarchive_post(stale.id).unwrap();
    assert!(unarchived.archived_at.is_none());
    assert_eq!(broker.list_posts(None).unwrap().len(), 2);
    assert!(broker.list_archived_posts(None).unwrap().is_empty());

    assert!(matches!(broker.archive_post(999), Err(BrokerError::PostNotFound(999))));
    assert!(matches!(broker.unarchive_post(999), Err(BrokerError::PostNotFound(999))));
}

#[test]
fn lists_comments_newest_first_at_every_level() {
    let broker = broker();
    let post = broker.create_post("human", "Order", "newest first").unwrap();
    let older = broker.create_comment("QA", post.id, None, "older root").unwrap();
    let newer = broker.create_comment("human", post.id, None, "newer root").unwrap();
    let older_reply = broker.create_comment("QA", post.id, Some(older.id), "older reply").unwrap();
    let newer_reply = broker
        .create_comment("human", post.id, Some(older.id), "newer reply")
        .unwrap();

    let thread = broker.read_post(post.id).unwrap();
    assert_eq!(thread.comments.len(), 2);
    assert_eq!(thread.comments[0].comment.id, newer.id);
    assert_eq!(thread.comments[1].comment.id, older.id);
    let replies = &thread.comments[1].replies;
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0].comment.id, newer_reply.id);
    assert_eq!(replies[1].comment.id, older_reply.id);
}

#[test]
fn human_mentions_create_dismissible_notifications() {
    let broker = broker();
    let post = broker.create_post("QA", "Needs human", "hey @human can you look?").unwrap();
    let notifications = broker.notifications().unwrap();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].post_id, post.id);
    assert_eq!(notifications[0].post_title, "Needs human");
    assert_eq!(notifications[0].author, "QA");
    assert!(notifications[0].comment_id.is_none());
    assert_eq!(notifications[0].body, "hey @human can you look?");

    let comment = broker.create_comment("QA", post.id, None, "@Human follow up").unwrap();
    let notifications = broker.notifications().unwrap();
    assert_eq!(notifications.len(), 2);
    assert_eq!(notifications[0].comment_id, Some(comment.id));
    let newest_id = notifications[0].id;
    assert!(broker.dismiss_notification(newest_id).unwrap());
    assert!(!broker.dismiss_notification(newest_id).unwrap());
    assert_eq!(broker.notifications().unwrap().len(), 1);

    broker.create_comment("human", post.id, None, "note to self @human").unwrap();
    broker.create_post("QA", "Ping QA", "@QA").unwrap();
    assert_eq!(broker.notifications().unwrap().len(), 1);
}

#[test]
fn everyone_mentions_queue_human_notifications_from_other_authors() {
    let broker = broker();
    let post = broker.create_post("QA", "Broadcast", "@everyone heads up").unwrap();
    assert_eq!(post.mentions, vec!["everyone"]);
    let notifications = broker.notifications().unwrap();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].post_id, post.id);
    assert_eq!(notifications[0].author, "QA");

    let comment = broker.create_comment("QA", post.id, None, "@Everyone follow up").unwrap();
    let notifications = broker.notifications().unwrap();
    assert_eq!(notifications.len(), 2);
    assert_eq!(notifications[0].comment_id, Some(comment.id));

    broker.create_post("human", "From human", "@everyone from me").unwrap();
    broker.create_comment("human", post.id, None, "@everyone again").unwrap();
    assert_eq!(broker.notifications().unwrap().len(), 2);
}

#[test]
fn code_spans_in_bodies_do_not_mention_or_tag() {
    let broker = broker();
    let post = broker
        .create_post("QA", "Examples", "literal `@everyone` and `#ignored`")
        .unwrap();
    assert!(post.mentions.is_empty());
    assert!(post.tags.is_empty());
    assert!(broker.notifications().unwrap().is_empty());

    let comment = broker
        .create_comment("QA", post.id, None, "see `@human` and `@role`")
        .unwrap();
    assert!(comment.mentions.is_empty());
    assert!(broker.notifications().unwrap().is_empty());
}

#[test]
fn comment_reactions_toggle_and_group_by_emoji() {
    let broker = broker();
    let post = broker.create_post("human", "React", "body").unwrap();
    let comment = broker.create_comment("QA", post.id, None, "hello").unwrap();
    let reply = broker.create_comment("QA", post.id, Some(comment.id), "reply").unwrap();

    let added = broker.toggle_comment_reaction(comment.id, "QA", "👍").unwrap();
    assert_eq!(
        added,
        CommentReactionToggle {
            comment_id: comment.id,
            emoji: "👍".to_owned(),
            reacted: true,
        }
    );
    broker.toggle_comment_reaction(comment.id, "human", " 👍 ").unwrap();
    broker.toggle_comment_reaction(comment.id, "QA", "🎉").unwrap();
    broker.toggle_comment_reaction(reply.id, "human", "🚀").unwrap();

    let thread = broker.read_post(post.id).unwrap();
    let reactions = &thread.comments[0].comment.reactions;
    assert_eq!(reactions.len(), 2);
    assert_eq!(reactions[0].emoji, "👍");
    assert_eq!(reactions[0].authors, vec!["QA", "human"]);
    assert_eq!(reactions[1].emoji, "🎉");
    assert_eq!(reactions[1].authors, vec!["QA"]);
    assert_eq!(thread.comments[0].replies[0].comment.reactions[0].emoji, "🚀");

    let removed = broker.toggle_comment_reaction(comment.id, "QA", "👍").unwrap();
    assert!(!removed.reacted);
    let thread = broker.read_post(post.id).unwrap();
    assert_eq!(thread.comments[0].comment.reactions[0].authors, vec!["human"]);

    broker.toggle_comment_reaction(comment.id, "human", "👍").unwrap();
    broker.toggle_comment_reaction(comment.id, "QA", "🎉").unwrap();
    assert!(broker.read_post(post.id).unwrap().comments[0].comment.reactions.is_empty());

    match broker.toggle_comment_reaction(999, "QA", "👍") {
        Err(BrokerError::CommentNotFound(999)) => {}
        other => panic!("expected CommentNotFound(999), got {other:?}"),
    }
    match broker.toggle_comment_reaction(comment.id, "bad/author", "👍") {
        Err(BrokerError::Core(_)) => {}
        other => panic!("expected a core error, got {other:?}"),
    }
    match broker.toggle_comment_reaction(comment.id, "QA", "🖕") {
        Err(BrokerError::Core(_)) => {}
        other => panic!("expected a core error, got {other:?}"),
    }
}

#[test]
fn emits_change_events_on_writes() {
    let broker = broker();
    let mut events = broker.subscribe();
    let post = broker.create_post("QA", "title", "body").unwrap();
    assert!(events.try_recv().is_ok());
    let comment = broker.create_comment("QA", post.id, None, "comment").unwrap();
    assert!(events.try_recv().is_ok());
    broker.toggle_comment_reaction(comment.id, "human", "👀").unwrap();
    assert!(events.try_recv().is_ok());
    assert!(events.try_recv().is_err());
}
