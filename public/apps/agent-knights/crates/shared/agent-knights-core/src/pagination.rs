use crate::{
    error::{CoreError, PaginationError},
    ids::{MessageId, ThoughtId},
};

pub const DEFAULT_PAGE_LIMIT: usize = 50;
pub const MAX_PAGE_LIMIT: usize = 200;

fn validate_limit(limit: usize) -> Result<(), CoreError> {
    if limit == 0 {
        Err(CoreError::InvalidPagination(PaginationError::ZeroLimit))
    } else if limit > MAX_PAGE_LIMIT {
        Err(CoreError::InvalidPagination(PaginationError::LimitTooLarge {
            max: MAX_PAGE_LIMIT,
        }))
    } else {
        Ok(())
    }
}

pub fn next_offset(total: usize, offset: usize, limit: usize) -> Option<usize> {
    let next = offset.saturating_add(limit);
    (next < total).then_some(next)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListGamesRequest {
    pub offset: usize,
    pub limit: usize,
}

impl ListGamesRequest {
    pub fn new(offset: usize, limit: usize) -> Result<Self, CoreError> {
        validate_limit(limit)?;
        Ok(Self { offset, limit })
    }
}

impl Default for ListGamesRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryPageRequest {
    pub offset: usize,
    pub limit: usize,
}

impl HistoryPageRequest {
    pub fn new(offset: usize, limit: usize) -> Result<Self, CoreError> {
        validate_limit(limit)?;
        Ok(Self { offset, limit })
    }
}

impl Default for HistoryPageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessagePageRequest {
    After { after: Option<MessageId>, limit: usize },
    Latest { limit: usize },
}

impl MessagePageRequest {
    pub fn new(after: Option<MessageId>, limit: usize) -> Result<Self, CoreError> {
        validate_limit(limit)?;
        Ok(Self::After { after, limit })
    }

    pub fn first(limit: usize) -> Result<Self, CoreError> { Self::new(None, limit) }

    pub fn latest(limit: usize) -> Result<Self, CoreError> {
        validate_limit(limit)?;
        Ok(Self::Latest { limit })
    }

    pub fn validated(self) -> Result<Self, CoreError> {
        match self {
            Self::After { after, limit } => Self::new(after, limit),
            Self::Latest { limit } => Self::latest(limit),
        }
    }
}

impl Default for MessagePageRequest {
    fn default() -> Self {
        Self::After {
            after: None,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThoughtPageRequest {
    pub after: Option<ThoughtId>,
    pub limit: usize,
}

impl ThoughtPageRequest {
    pub fn new(after: Option<ThoughtId>, limit: usize) -> Result<Self, CoreError> {
        validate_limit(limit)?;
        Ok(Self { after, limit })
    }

    pub fn first(limit: usize) -> Result<Self, CoreError> { Self::new(None, limit) }
}

impl Default for ThoughtPageRequest {
    fn default() -> Self {
        Self {
            after: None,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_limit_is_rejected() {
        let error = ListGamesRequest::new(0, 0).unwrap_err();
        assert_eq!(error, CoreError::InvalidPagination(PaginationError::ZeroLimit));
        assert!(HistoryPageRequest::new(0, 0).is_err());
        assert!(MessagePageRequest::first(0).is_err());
        assert!(MessagePageRequest::latest(0).is_err());
        assert!(ThoughtPageRequest::first(0).is_err());
    }

    #[test]
    fn oversized_limit_is_rejected_by_every_request_type() {
        let expected = CoreError::InvalidPagination(PaginationError::LimitTooLarge { max: MAX_PAGE_LIMIT });
        assert_eq!(ListGamesRequest::new(0, MAX_PAGE_LIMIT + 1).unwrap_err(), expected);
        assert_eq!(HistoryPageRequest::new(0, MAX_PAGE_LIMIT + 1).unwrap_err(), expected);
        assert_eq!(MessagePageRequest::first(MAX_PAGE_LIMIT + 1).unwrap_err(), expected);
        assert_eq!(MessagePageRequest::latest(MAX_PAGE_LIMIT + 1).unwrap_err(), expected);
        assert_eq!(ThoughtPageRequest::first(MAX_PAGE_LIMIT + 1).unwrap_err(), expected);
        assert!(ListGamesRequest::new(0, MAX_PAGE_LIMIT).is_ok());
    }

    #[test]
    fn next_offset_stops_at_end() {
        assert_eq!(next_offset(100, 0, 50), Some(50));
        assert_eq!(next_offset(100, 50, 50), None);
        assert_eq!(next_offset(120, 100, 50), None);
        assert_eq!(next_offset(0, 0, 50), None);
    }
}
