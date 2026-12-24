use serde::Serialize;

use crate::{CoreError, normalize_author};

/// Emoji the board accepts as comment reactions. The UI offers the same palette.
pub const COMMENT_REACTION_EMOJIS: [&str; 6] = ["👍", "🔥", "🎉", "👀", "🚀", "😄"];

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CommentReaction {
    pub emoji: String,
    pub authors: Vec<String>,
}

/// Result of toggling one author's reaction on a comment.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CommentReactionToggle {
    pub comment_id: i64,
    pub emoji: String,
    pub reacted: bool,
}

pub fn normalize_reaction(author: &str, emoji: &str) -> Result<(String, String), CoreError> {
    let author = normalize_author(author)?;
    let trimmed = emoji.trim();
    if !COMMENT_REACTION_EMOJIS.contains(&trimmed) {
        return Err(CoreError::InvalidReaction(emoji.to_owned()));
    }
    Ok((author, trimmed.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_need_a_known_emoji_and_valid_author() {
        assert_eq!(
            normalize_reaction("  QA ", " 🎉 ").unwrap(),
            ("QA".to_owned(), "🎉".to_owned())
        );
        assert!(normalize_reaction("bad/author", "🎉").is_err());
        assert!(normalize_reaction("QA", "🖕").is_err());
        assert!(normalize_reaction("QA", "").is_err());
    }
}
