use std::fmt::{self, Display, Formatter};

use agent_knights_wire::{bearer_token, constant_time_eq};
use rmcp::{
    ErrorData,
    handler::server::common::{AsRequestContext, FromContextPart},
    model::Extensions,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminAuthError {
    NotConfigured,
    MissingOrInvalid,
}

impl Display for AdminAuthError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            AdminAuthError::NotConfigured => formatter.write_str("admin API key is not configured for this server"),
            AdminAuthError::MissingOrInvalid => formatter.write_str("missing or invalid admin API key"),
        }
    }
}

impl std::error::Error for AdminAuthError {}

/// Request-scoped admin auth context extracted from the MCP request.
///
/// Default-deny: a missing transport context is [`AdminAuthContext::Missing`],
/// which never verifies. Only an explicitly constructed [`AdminAuthContext::local`]
/// (or the server's explicit local-stdio trust) bypasses the bearer key. HTTP
/// requests validate `Authorization: Bearer <key>` case-insensitively.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdminAuthContext {
    /// Explicitly trusted local caller (stdio or direct in-process invocation).
    Local,
    /// Streamable HTTP request carrying the original `http::request::Parts`.
    Http { authorization: Option<String> },
    /// No usable transport context; default deny.
    Missing,
}

impl Default for AdminAuthContext {
    fn default() -> Self { Self::Missing }
}

impl AdminAuthContext {
    pub fn local() -> Self { Self::Local }

    pub fn missing() -> Self { Self::Missing }

    pub fn http(authorization: Option<String>) -> Self { Self::Http { authorization } }

    pub fn is_local(&self) -> bool {
        match self {
            AdminAuthContext::Local => true,
            AdminAuthContext::Http { .. } | AdminAuthContext::Missing => false,
        }
    }

    pub fn is_missing(&self) -> bool {
        match self {
            AdminAuthContext::Missing => true,
            AdminAuthContext::Local | AdminAuthContext::Http { .. } => false,
        }
    }

    pub fn verify(&self, expected: Option<&str>) -> Result<(), AdminAuthError> {
        match self {
            AdminAuthContext::Local => Ok(()),
            AdminAuthContext::Missing => Err(AdminAuthError::MissingOrInvalid),
            AdminAuthContext::Http { authorization } => {
                let Some(expected) = expected else {
                    return Err(AdminAuthError::NotConfigured);
                };
                let provided = authorization.as_deref().and_then(bearer_token);
                match provided {
                    Some(token) if constant_time_eq(token.as_bytes(), expected.as_bytes()) => Ok(()),
                    _ => Err(AdminAuthError::MissingOrInvalid),
                }
            }
        }
    }

    fn from_extensions(extensions: &Extensions) -> Self {
        let Some(parts) = extensions.get::<http::request::Parts>() else {
            return Self::Missing;
        };
        let authorization = parts
            .headers
            .get(http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Self::Http { authorization }
    }
}

impl<C> FromContextPart<C> for AdminAuthContext
where
    C: AsRequestContext,
{
    fn from_context_part(context: &mut C) -> Result<Self, ErrorData> {
        Ok(Self::from_extensions(&context.as_request_context().extensions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts_with_authorization(value: Option<&str>) -> http::request::Parts {
        let mut builder = http::Request::builder().method("POST").uri("/mcp");
        if let Some(value) = value {
            builder = builder.header(http::header::AUTHORIZATION, value);
        }
        let (parts, ()) = builder.body(()).unwrap().into_parts();
        parts
    }

    #[test]
    fn missing_context_defaults_to_deny() {
        let auth = AdminAuthContext::default();
        assert!(auth.is_missing());
        assert!(auth.verify(Some("secret")).is_err());
        assert!(auth.verify(None).is_err());
    }

    #[test]
    fn http_context_requires_matching_bearer_case_insensitively() {
        let auth = AdminAuthContext::http(Some("bearer secret".to_owned()));
        assert!(auth.verify(Some("secret")).is_ok());
        assert!(auth.verify(Some("other")).is_err());
        assert!(auth.verify(None).is_err());

        let wrong_scheme = AdminAuthContext::http(Some("Basic secret".to_owned()));
        assert!(wrong_scheme.verify(Some("secret")).is_err());
        let missing_header = AdminAuthContext::http(None);
        assert!(missing_header.verify(Some("secret")).is_err());
    }

    #[test]
    fn from_context_part_denies_without_http_parts_and_parses_present_parts() {
        let mut empty = Extensions::default();
        let no_parts = AdminAuthContext::from_extensions(&empty);
        assert_eq!(no_parts, AdminAuthContext::Missing);
        assert!(no_parts.verify(Some("secret")).is_err());

        empty.insert(parts_with_authorization(Some("BEARER secret")));
        let with_parts = AdminAuthContext::from_extensions(&empty);
        assert!(with_parts.verify(Some("secret")).is_ok());
    }
}
