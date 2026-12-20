use rmcp::{
    ErrorData,
    handler::server::common::{AsRequestContext, FromContextPart},
};

/// Request-scoped admin auth context extracted from the MCP request.
///
/// Streamable HTTP requests carry the original `http::request::Parts`, so admin
/// tools can validate `Authorization: Bearer <key>`. Non-HTTP transports (local
/// stdio) have no HTTP parts and are treated as trusted local callers.
#[derive(Clone, Debug, Default)]
pub struct AdminAuthContext {
    is_http: bool,
    authorization: Option<String>,
}

impl AdminAuthContext {
    pub fn local() -> Self { Self::default() }

    pub fn verify(&self, expected: Option<&str>) -> Result<(), String> {
        if !self.is_http {
            return Ok(());
        }
        let Some(expected) = expected else {
            return Err("admin API key is not configured for this server".to_owned());
        };
        let provided = self
            .authorization
            .as_deref()
            .and_then(|value| value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer ")))
            .map(str::trim);
        match provided {
            Some(token) if constant_time_eq(token.as_bytes(), expected.as_bytes()) => Ok(()),
            _ => Err("missing or invalid admin API key".to_owned()),
        }
    }
}

impl<C> FromContextPart<C> for AdminAuthContext
where
    C: AsRequestContext,
{
    fn from_context_part(context: &mut C) -> Result<Self, ErrorData> {
        let extensions = &context.as_request_context().extensions;
        let Some(parts) = extensions.get::<http::request::Parts>() else {
            return Ok(Self::local());
        };
        let authorization = parts
            .headers
            .get(http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(Self {
            is_http: true,
            authorization,
        })
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().zip(right).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}
