use std::time::Duration;

use agent_knights_core::{
    CoreError, PaginationError,
    pagination::{DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT},
};

pub const DEFAULT_UPDATES_TIMEOUT_MS: u64 = 30_000;
pub const MAX_UPDATES_TIMEOUT_MS: u64 = 120_000;

/// Shared pagination policy for adapters: default when omitted, reject zero
/// (core validation), clamp oversized limits to the core cap.
pub fn resolve_page_limit(limit: Option<usize>) -> Result<usize, CoreError> {
    match limit {
        None => Ok(DEFAULT_PAGE_LIMIT),
        Some(0) => Err(CoreError::InvalidPagination(PaginationError::ZeroLimit)),
        Some(limit) => Ok(limit.min(MAX_PAGE_LIMIT)),
    }
}

/// Shared long-poll bounds: default 30s, clamp pathological values to 2 min.
pub fn resolve_updates_timeout(timeout_ms: Option<u64>) -> Duration {
    let millis = timeout_ms.unwrap_or(DEFAULT_UPDATES_TIMEOUT_MS).min(MAX_UPDATES_TIMEOUT_MS);
    Duration::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_limit_policy_defaults_rejects_zero_and_clamps() {
        assert_eq!(resolve_page_limit(None).unwrap(), DEFAULT_PAGE_LIMIT);
        assert!(matches!(
            resolve_page_limit(Some(0)),
            Err(CoreError::InvalidPagination(PaginationError::ZeroLimit))
        ));
        assert_eq!(resolve_page_limit(Some(25)).unwrap(), 25);
        assert_eq!(resolve_page_limit(Some(MAX_PAGE_LIMIT + 10)).unwrap(), MAX_PAGE_LIMIT);
    }

    #[test]
    fn updates_timeout_is_bounded() {
        assert_eq!(
            resolve_updates_timeout(None),
            Duration::from_millis(DEFAULT_UPDATES_TIMEOUT_MS)
        );
        assert_eq!(resolve_updates_timeout(Some(20)), Duration::from_millis(20));
        assert_eq!(
            resolve_updates_timeout(Some(u64::MAX)),
            Duration::from_millis(MAX_UPDATES_TIMEOUT_MS)
        );
    }
}
