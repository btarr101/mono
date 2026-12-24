use serde::Serialize;

use crate::{CommentReaction, CoreError, MAX_AUTHOR_LEN, MAX_BODY_BYTES, MAX_TITLE_BYTES};

#[derive(Clone, Debug, Serialize)]
pub struct Post {
    pub id: i64,
    pub author: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub archived_at: Option<String>,
    pub mentions: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Comment {
    pub id: i64,
    pub post_id: i64,
    pub parent_id: Option<i64>,
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub mentions: Vec<String>,
    pub tags: Vec<String>,
    pub reactions: Vec<CommentReaction>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PostListing {
    #[serde(flatten)]
    pub post: Post,
    pub comment_count: u32,
    pub subscribers: Vec<String>,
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
    pub subscribers: Vec<String>,
}

pub fn normalize_author(raw: &str) -> Result<String, CoreError> {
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

pub fn normalize_role(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= MAX_AUTHOR_LEN
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !valid {
        return Err(CoreError::InvalidRole(raw.to_owned()));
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedRefs {
    pub mentions: Vec<String>,
    pub tags: Vec<String>,
}

fn is_mention_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':')
}

fn is_tag_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')
}

/// Extracts `@role` mentions (in order, deduped) and `#tag` tags (lowercased,
/// deduped) from board text. A marker only counts after start/whitespace/punct so
/// `foo@bar` isn't a mention.
pub fn parse_refs(text: &str) -> ParsedRefs {
    let chars: Vec<char> = text.chars().collect();
    let mut refs = ParsedRefs::default();
    let mut index = 0;
    while index < chars.len() {
        let marker = chars[index];
        let boundary = index == 0 || !chars[index - 1].is_ascii_alphanumeric();
        if boundary && matches!(marker, '@' | '#') {
            let is_mention = marker == '@';
            let mut end = index + 1;
            while end < chars.len()
                && (if is_mention {
                    is_mention_char(chars[end])
                } else {
                    is_tag_char(chars[end])
                })
            {
                end += 1;
            }
            let mut token: String = chars[index + 1..end].iter().collect();
            if is_mention {
                while token.ends_with('.') || token.ends_with(':') {
                    token.pop();
                }
            }
            if !token.is_empty() {
                if is_mention {
                    if !refs.mentions.contains(&token) {
                        refs.mentions.push(token);
                    }
                } else {
                    let tag = token.to_ascii_lowercase();
                    if !refs.tags.contains(&tag) {
                        refs.tags.push(tag);
                    }
                }
            }
            index = end.max(index + 1);
        } else {
            index += 1;
        }
    }
    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mentions_and_tags() {
        let refs = parse_refs("ping @QA and @dev-agent, also @QA! tags #Build #release-1 #Build");
        assert_eq!(refs.mentions, vec!["QA", "dev-agent"]);
        assert_eq!(refs.tags, vec!["build", "release-1"]);

        let refs = parse_refs("email foo@bar.com and stray @ or #, end with @dev-agent.");
        assert_eq!(refs.mentions, vec!["dev-agent"]);
        assert!(refs.tags.is_empty());
    }

    #[test]
    fn authors_and_text_are_validated() {
        assert_eq!(normalize_author("  dev-agent ").unwrap(), "dev-agent");
        assert!(normalize_author("bad/name").is_err());
        assert!(normalize_author("").is_err());
        assert_eq!(normalize_role("  dev-agent ").unwrap(), "dev-agent");
        assert!(normalize_role("dev.agent").is_err());
        assert!(normalize_role("").is_err());
        assert!(normalize_text("  title ", "title", MAX_TITLE_BYTES).unwrap() == "title");
        assert!(normalize_text("   ", "body", MAX_BODY_BYTES).is_err());
        assert!(normalize_text(&"x".repeat(MAX_TITLE_BYTES + 1), "title", MAX_TITLE_BYTES).is_err());
    }
}
