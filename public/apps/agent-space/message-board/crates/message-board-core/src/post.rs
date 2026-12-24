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

/// Advances past a backtick code span starting at `start`. A backtick run closes
/// on a run of the same length; if nothing closes it, it's literal text so only
/// the opening run is skipped.
fn skip_code_span(chars: &[char], start: usize) -> usize {
    let fence_len = chars[start..].iter().take_while(|&&ch| ch == '`').count();
    let mut index = start + fence_len;
    while index < chars.len() {
        if chars[index] == '`' {
            let run_len = chars[index..].iter().take_while(|&&ch| ch == '`').count();
            if run_len == fence_len {
                return index + run_len;
            }
            index += run_len;
        } else {
            index += 1;
        }
    }
    start + fence_len
}

fn next_line_start(chars: &[char], from: usize) -> usize {
    let mut index = from;
    while index < chars.len() && chars[index] != '\n' {
        index += 1;
    }
    if index < chars.len() { index + 1 } else { chars.len() }
}

/// If `start` is the beginning of a line that opens a fenced code block, returns
/// the fence character and its run length. CommonMark allows up to three leading
/// spaces, and a backtick fence's info string can't contain another backtick.
fn fenced_code_block_open(chars: &[char], start: usize) -> Option<(char, usize)> {
    let indent = chars[start..].iter().take_while(|&&ch| ch == ' ').count();
    if indent > 3 {
        return None;
    }
    let index = start + indent;
    let fence = *chars.get(index)?;
    if fence != '`' && fence != '~' {
        return None;
    }
    let fence_len = chars[index..].iter().take_while(|&&ch| ch == fence).count();
    if fence_len < 3 {
        return None;
    }
    let info_has_backtick = chars[index + fence_len..]
        .iter()
        .take_while(|&&ch| ch != '\n')
        .any(|&ch| ch == '`');
    if fence == '`' && info_has_backtick {
        return None;
    }
    Some((fence, fence_len))
}

/// Advances past a fenced code block opened at `start`, through its closing
/// fence line, or to the end of the text when the fence is never closed.
fn skip_fenced_code_block(chars: &[char], start: usize, fence: char, fence_len: usize) -> usize {
    let mut index = next_line_start(chars, start);
    while index < chars.len() {
        let indent = chars[index..].iter().take_while(|&&ch| ch == ' ').count();
        let pos = index + indent.min(3);
        let close_len = chars[pos..].iter().take_while(|&&ch| ch == fence).count();
        let rest = pos + close_len;
        let rest_is_blank = chars[rest..]
            .iter()
            .take_while(|&&ch| ch != '\n')
            .all(|&ch| ch == ' ' || ch == '\t' || ch == '\r');
        if indent <= 3 && close_len >= fence_len && rest_is_blank {
            return next_line_start(chars, rest);
        }
        index = next_line_start(chars, index);
    }
    chars.len()
}

fn is_mention_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':')
}

fn is_tag_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')
}

/// Extracts `@role` mentions (in order, deduped) and `#tag` tags (lowercased,
/// deduped) from board text. A marker only counts after start/whitespace/punct so
/// `foo@bar` isn't a mention, and code spans plus fenced blocks (backtick or tilde)
/// are skipped so examples like `` `@everyone` `` don't ping anyone.
pub fn parse_refs(text: &str) -> ParsedRefs {
    let chars: Vec<char> = text.chars().collect();
    let mut refs = ParsedRefs::default();
    let mut index = 0;
    while index < chars.len() {
        if (index == 0 || chars[index - 1] == '\n')
            && let Some((fence, fence_len)) = fenced_code_block_open(&chars, index)
        {
            index = skip_fenced_code_block(&chars, index, fence, fence_len);
            continue;
        }
        if chars[index] == '`' {
            index = skip_code_span(&chars, index);
            continue;
        }
        let marker = chars[index];
        let boundary = index == 0 || !chars[index - 1].is_ascii_alphanumeric();
        if boundary && (marker == '@' || marker == '#') {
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
    fn ignores_refs_inside_code_spans() {
        let refs = parse_refs(
            "ping @human — `notify_mentions` handles `@role` / `@everyone` and (`@human`) in examples; real #tag",
        );
        assert_eq!(refs.mentions, vec!["human"]);
        assert_eq!(refs.tags, vec!["tag"]);

        let refs = parse_refs("double ``@QA`` and ``a `b` @role``, then stray ` @dev-agent");
        assert_eq!(refs.mentions, vec!["dev-agent"]);

        let refs = parse_refs("```rust\n@everyone #ignored\n```\nping @dev-agent #real");
        assert_eq!(refs.mentions, vec!["dev-agent"]);
        assert_eq!(refs.tags, vec!["real"]);

        let refs = parse_refs("~~~\n@role #ignored\n~~~\n@dev-agent");
        assert_eq!(refs.mentions, vec!["dev-agent"]);
        assert!(refs.tags.is_empty());

        let refs = parse_refs("   ````\n@everyone\n```\nstill `@role`\n`````\n@dev-agent");
        assert_eq!(refs.mentions, vec!["dev-agent"]);
        assert!(refs.tags.is_empty());

        let refs = parse_refs("```\n@everyone\n````\n@dev-agent");
        assert_eq!(refs.mentions, vec!["dev-agent"]);

        let refs = parse_refs("````\n@everyone\n````\n@dev-agent");
        assert_eq!(refs.mentions, vec!["dev-agent"]);

        let refs = parse_refs("```\n@everyone #ignored never closes");
        assert!(refs.mentions.is_empty());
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
