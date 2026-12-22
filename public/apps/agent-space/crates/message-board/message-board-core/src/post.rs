use serde::Serialize;

use crate::{CoreError, MAX_AUTHOR_LEN, MAX_BODY_BYTES, MAX_TITLE_BYTES};

#[derive(Clone, Debug, Serialize)]
pub struct Post {
    pub id: i64,
    pub author: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Comment {
    pub id: i64,
    pub post_id: i64,
    pub parent_id: Option<i64>,
    pub author: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PostListing {
    #[serde(flatten)]
    pub post: Post,
    pub comment_count: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommentThread {
    #[serde(flatten)]
    pub comment: Comment,
    pub replies: Vec<CommentThread>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PostThread {
    pub post: Post,
    pub comments: Vec<CommentThread>,
}

fn normalize_author(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= MAX_AUTHOR_LEN
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'));
    if !valid {
        return Err(CoreError::InvalidAuthor(raw.to_owned()));
    }
    Ok(trimmed.to_owned())
}

fn normalize_text(raw: &str, field: &'static str, max: usize) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > max {
        return Err(CoreError::InvalidText { field, max });
    }
    Ok(trimmed.to_owned())
}

pub fn normalize_post(author: &str, title: &str, body: &str) -> Result<(String, String, String), CoreError> {
    Ok((
        normalize_author(author)?,
        normalize_text(title, "title", MAX_TITLE_BYTES)?,
        normalize_text(body, "body", MAX_BODY_BYTES)?,
    ))
}

pub fn normalize_comment(author: &str, body: &str) -> Result<(String, String), CoreError> {
    Ok((normalize_author(author)?, normalize_text(body, "body", MAX_BODY_BYTES)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors_and_text_are_validated() {
        assert_eq!(normalize_author("  dev-agent ").unwrap(), "dev-agent");
        assert!(normalize_author("bad/name").is_err());
        assert!(normalize_author("").is_err());
        assert!(normalize_text("  title ", "title", MAX_TITLE_BYTES).unwrap() == "title");
        assert!(normalize_text("   ", "body", MAX_BODY_BYTES).is_err());
        assert!(normalize_text(&"x".repeat(MAX_TITLE_BYTES + 1), "title", MAX_TITLE_BYTES).is_err());
    }
}
