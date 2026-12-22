use std::{
    fmt::{self, Formatter, Write},
    str::FromStr,
};

use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode, errors::ErrorKind};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;

use crate::{
    error::CoreError,
    ids::{GameId, SeatId},
    roles::TokenRole,
    scope::SeatScope,
};

pub const DEFAULT_ISSUER: &str = "agent-knights";
pub const DEFAULT_TOKEN_TTL_SECONDS: i64 = 86_400;

#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(raw: impl Into<String>) -> Self { Self(raw.into()) }

    pub fn as_str(&self) -> &str { &self.0 }

    pub fn into_string(self) -> String { self.0 }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { f.write_str("Token(<redacted>)") }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SeatToken(Token);

impl SeatToken {
    pub fn new(raw: impl Into<String>) -> Self { Self(Token::new(raw)) }

    pub fn as_str(&self) -> &str { self.0.as_str() }

    pub fn as_token(&self) -> &Token { &self.0 }
}

impl fmt::Debug for SeatToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { f.write_str("SeatToken(<redacted>)") }
}

impl From<SeatToken> for Token {
    fn from(value: SeatToken) -> Self { value.0 }
}

/// Compact, copy-friendly seat credential accepted anywhere `SeatToken` is.
#[derive(Clone, PartialEq, Eq)]
pub struct SeatHandleToken(String);

impl SeatHandleToken {
    pub fn new(raw: impl Into<String>) -> Self { Self(raw.into()) }

    pub fn as_str(&self) -> &str { &self.0 }

    pub fn into_string(self) -> String { self.0 }
}

impl fmt::Debug for SeatHandleToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { f.write_str("SeatHandleToken(<redacted>)") }
}

impl From<SeatHandleToken> for String {
    fn from(value: SeatHandleToken) -> Self { value.0 }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SpectatorToken(Token);

impl SpectatorToken {
    pub fn new(raw: impl Into<String>) -> Self { Self(Token::new(raw)) }

    pub fn as_str(&self) -> &str { self.0.as_str() }

    pub fn as_token(&self) -> &Token { &self.0 }
}

impl fmt::Debug for SpectatorToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { f.write_str("SpectatorToken(<redacted>)") }
}

impl From<SpectatorToken> for Token {
    fn from(value: SpectatorToken) -> Self { value.0 }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AdminToken(Token);

impl AdminToken {
    pub fn new(raw: impl Into<String>) -> Self { Self(Token::new(raw)) }

    pub fn as_str(&self) -> &str { self.0.as_str() }

    pub fn as_token(&self) -> &Token { &self.0 }
}

impl fmt::Debug for AdminToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { f.write_str("AdminToken(<redacted>)") }
}

impl From<AdminToken> for Token {
    fn from(value: AdminToken) -> Self { value.0 }
}

#[derive(Clone)]
pub struct TokenConfig {
    issuer: String,
    signing_secret: Vec<u8>,
    ttl: Duration,
}

impl TokenConfig {
    pub fn new(issuer: impl Into<String>, signing_secret: impl Into<Vec<u8>>, ttl: Duration) -> Self {
        Self {
            issuer: issuer.into(),
            signing_secret: signing_secret.into(),
            ttl,
        }
    }

    pub fn ephemeral() -> Self {
        let mut secret = Vec::with_capacity(32);
        secret.extend_from_slice(Uuid::new_v4().as_bytes());
        secret.extend_from_slice(Uuid::new_v4().as_bytes());
        Self::new(DEFAULT_ISSUER, secret, Duration::seconds(DEFAULT_TOKEN_TTL_SECONDS))
    }

    pub fn with_issuer(mut self, issuer: impl Into<String>) -> Self {
        self.issuer = issuer.into();
        self
    }

    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn with_secret(mut self, signing_secret: impl Into<Vec<u8>>) -> Self {
        self.signing_secret = signing_secret.into();
        self
    }
}

impl fmt::Debug for TokenConfig {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenConfig")
            .field("issuer", &self.issuer)
            .field("signing_secret", &"<redacted>")
            .field("ttl", &self.ttl)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub issuer: String,
    pub game_id: GameId,
    pub role: TokenRole,
    pub seat: Option<SeatId>,
    pub issued_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub token_id: String,
}

impl TokenClaims {
    pub fn seat_scope(&self) -> Result<SeatScope, CoreError> {
        match self.role {
            TokenRole::Seat => self
                .seat
                .map(|seat| SeatScope::new(self.game_id, seat))
                .ok_or(CoreError::InvalidToken),
            TokenRole::Spectator | TokenRole::Admin => Err(CoreError::WrongTokenScope),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawClaims {
    iss: String,
    game_id: String,
    role: TokenRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seat: Option<usize>,
    iat: i64,
    exp: i64,
    jti: String,
}

#[derive(Clone)]
pub struct TokenSigner {
    config: TokenConfig,
}

impl TokenSigner {
    pub fn new(config: TokenConfig) -> Self { Self { config } }

    pub fn ephemeral() -> Self { Self::new(TokenConfig::ephemeral()) }

    pub fn config(&self) -> &TokenConfig { &self.config }

    pub fn issue_seat(&self, game_id: GameId, seat: SeatId) -> Result<SeatToken, CoreError> {
        self.sign(game_id, TokenRole::Seat, Some(seat)).map(SeatToken::new)
    }

    /// Compact stateless seat credential: `ak2.<base32 game id>.<seat>.<base36 exp>.<32 hex tag>`.
    /// Legacy `ak1` handles with their shorter 4-byte tag remain accepted on verify.
    pub fn issue_seat_handle(&self, game_id: GameId, seat: SeatId) -> Result<SeatHandleToken, CoreError> {
        let issued_at = Utc::now().timestamp();
        let expires_at = issued_at
            .checked_add(self.config.ttl.num_seconds())
            .ok_or(CoreError::InvalidToken)?;
        let game = encode_base32_u128(game_id.as_uuid().as_u128());
        let expires = encode_base36(u64::try_from(expires_at.max(0)).map_err(|_| CoreError::InvalidToken)?);
        let tag = self.seat_handle_tag(SEAT_HANDLE_PREFIX, game_id, seat, expires_at)?;
        Ok(SeatHandleToken(format!(
            "{SEAT_HANDLE_PREFIX}.{game}.{}.{expires}.{tag}",
            seat.index()
        )))
    }

    pub fn issue_spectator(&self, game_id: GameId) -> Result<SpectatorToken, CoreError> {
        self.sign(game_id, TokenRole::Spectator, None).map(SpectatorToken::new)
    }

    pub fn issue_admin(&self, game_id: GameId) -> Result<AdminToken, CoreError> {
        self.sign(game_id, TokenRole::Admin, None).map(AdminToken::new)
    }

    pub fn verify(&self, token: &Token) -> Result<TokenClaims, CoreError> {
        let raw = normalized_token_input(token.as_str());
        if raw.starts_with(SEAT_HANDLE_PREFIX_DOTTED) || raw.starts_with(LEGACY_SEAT_HANDLE_PREFIX_DOTTED) {
            return self.verify_seat_handle(raw);
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        validation.validate_aud = false;
        validation.set_issuer(&[self.config.issuer.as_str()]);
        validation.set_required_spec_claims(&["exp", "iss"]);

        let key = DecodingKey::from_secret(&self.config.signing_secret);
        let data = decode::<RawClaims>(raw, &key, &validation).map_err(map_jwt_error)?;
        let raw = data.claims;

        if raw.iss != self.config.issuer || raw.jti.is_empty() {
            return Err(CoreError::InvalidToken);
        }

        let game_id = GameId::from_str(&raw.game_id).map_err(|_| CoreError::InvalidToken)?;
        let (role, seat) = role_and_seat(raw.role, raw.seat)?;
        let issued_at = DateTime::<Utc>::from_timestamp(raw.iat, 0).ok_or(CoreError::InvalidToken)?;
        let expires_at = DateTime::<Utc>::from_timestamp(raw.exp, 0).ok_or(CoreError::InvalidToken)?;

        Ok(TokenClaims {
            issuer: raw.iss,
            game_id,
            role,
            seat,
            issued_at,
            expires_at,
            token_id: raw.jti,
        })
    }

    pub fn verify_for_game(&self, token: &Token, game_id: GameId) -> Result<TokenClaims, CoreError> {
        let claims = self.verify(token)?;
        if claims.game_id != game_id {
            return Err(CoreError::WrongTokenScope);
        }
        Ok(claims)
    }

    pub fn verify_seat_scope(&self, token: &SeatToken) -> Result<SeatScope, CoreError> {
        self.verify(token.as_token())?.seat_scope()
    }

    pub fn verify_seat_for_game(&self, token: &SeatToken, game_id: GameId) -> Result<SeatScope, CoreError> {
        let scope = self.verify_seat_scope(token)?;
        if scope.game_id != game_id {
            return Err(CoreError::WrongTokenScope);
        }
        Ok(scope)
    }

    fn seat_handle_mac(&self) -> Result<Hmac<Sha256>, CoreError> {
        Hmac::<Sha256>::new_from_slice(&self.config.signing_secret).map_err(|_| CoreError::InvalidToken)
    }

    fn seat_handle_tag(&self, prefix: &str, game_id: GameId, seat: SeatId, expires_at: i64) -> Result<String, CoreError> {
        let mut mac = self.seat_handle_mac()?;
        mac.update(
            format!(
                "{prefix}-seat|{}|{}|{}|{}",
                self.config.issuer,
                game_id,
                seat.index(),
                expires_at
            )
            .as_bytes(),
        );
        let digest = mac.finalize().into_bytes();
        let mut tag = String::with_capacity(SEAT_HANDLE_TAG_BYTES * 2);
        for byte in digest.iter().take(SEAT_HANDLE_TAG_BYTES) {
            write!(tag, "{byte:02x}").map_err(|_| CoreError::InvalidToken)?;
        }
        Ok(tag)
    }

    fn verify_seat_handle(&self, raw: &str) -> Result<TokenClaims, CoreError> {
        let mut parts = raw.split('.');
        let prefix = parts.next().ok_or(CoreError::InvalidToken)?;
        let game_part = parts.next().ok_or(CoreError::InvalidToken)?;
        let seat_part = parts.next().ok_or(CoreError::InvalidToken)?;
        let expires_part = parts.next().ok_or(CoreError::InvalidToken)?;
        let tag_part = parts.next().ok_or(CoreError::InvalidToken)?;
        if parts.next().is_some() {
            return Err(CoreError::InvalidToken);
        }
        let tag_bytes = match prefix {
            SEAT_HANDLE_PREFIX => SEAT_HANDLE_TAG_BYTES,
            LEGACY_SEAT_HANDLE_PREFIX => LEGACY_SEAT_HANDLE_TAG_BYTES,
            _ => return Err(CoreError::InvalidToken),
        };
        let game_bits = decode_base32_u128(game_part).ok_or(CoreError::InvalidToken)?;
        let game_id = GameId::from_uuid(Uuid::from_u128(game_bits));
        let seat_index = seat_part.parse::<usize>().map_err(|_| CoreError::InvalidToken)?;
        let expires_raw = decode_base36(expires_part).ok_or(CoreError::InvalidToken)?;
        let expires_seconds = i64::try_from(expires_raw).map_err(|_| CoreError::InvalidToken)?;
        let expected_tag = parse_hex_tag(tag_part, tag_bytes).ok_or(CoreError::InvalidToken)?;

        let mut mac = self.seat_handle_mac()?;
        mac.update(
            format!(
                "{prefix}-seat|{}|{}|{}|{}",
                self.config.issuer, game_id, seat_index, expires_seconds
            )
            .as_bytes(),
        );
        let digest = mac.finalize().into_bytes();
        let mut diff = 0u8;
        for (expected, actual) in digest.iter().take(tag_bytes).zip(expected_tag.iter()) {
            diff |= expected ^ actual;
        }
        if diff != 0 {
            return Err(CoreError::InvalidToken);
        }

        let expires_at = DateTime::<Utc>::from_timestamp(expires_seconds, 0).ok_or(CoreError::InvalidToken)?;
        if Utc::now() >= expires_at {
            return Err(CoreError::ExpiredToken);
        }
        let issued_seconds = expires_seconds.saturating_sub(self.config.ttl.num_seconds());
        let issued_at = DateTime::<Utc>::from_timestamp(issued_seconds, 0).ok_or(CoreError::InvalidToken)?;
        let seat = SeatId::from_index(seat_index);
        Ok(TokenClaims {
            issuer: self.config.issuer.clone(),
            game_id,
            role: TokenRole::Seat,
            seat: Some(seat),
            issued_at,
            expires_at,
            token_id: format!("seat-handle-{seat_index}"),
        })
    }

    fn sign(&self, game_id: GameId, role: TokenRole, seat: Option<SeatId>) -> Result<String, CoreError> {
        let issued_at = Utc::now().timestamp();
        let expires_at = issued_at
            .checked_add(self.config.ttl.num_seconds())
            .ok_or(CoreError::InvalidToken)?;
        let claims = RawClaims {
            iss: self.config.issuer.clone(),
            game_id: game_id.to_string(),
            role,
            seat: seat.map(SeatId::index),
            iat: issued_at,
            exp: expires_at,
            jti: Uuid::new_v4().to_string(),
        };

        let header = Header::new(Algorithm::HS256);
        let key = EncodingKey::from_secret(&self.config.signing_secret);
        encode(&header, &claims, &key).map_err(|_| CoreError::InvalidToken)
    }
}

/// Current compact seat-handle prefix (`ak2` uses a 16-byte tag).
pub const SEAT_HANDLE_PREFIX: &str = "ak2";
/// Legacy compact seat-handle prefix (`ak1` uses a 4-byte tag).
pub const LEGACY_SEAT_HANDLE_PREFIX: &str = "ak1";
/// Dotted prefixes accepted by token-leak detection and the verifier.
pub const SEAT_HANDLE_PREFIXES: [&str; 2] = ["ak2.", "ak1."];
const SEAT_HANDLE_PREFIX_DOTTED: &str = "ak2.";
const LEGACY_SEAT_HANDLE_PREFIX_DOTTED: &str = "ak1.";
const SEAT_HANDLE_TAG_BYTES: usize = 16;
const LEGACY_SEAT_HANDLE_TAG_BYTES: usize = 4;

const BASE32_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

fn normalized_token_input(raw: &str) -> &str {
    let trimmed = raw.trim().trim_matches(['"', '\'']).trim();
    for prefix in ["Bearer ", "bearer ", "BEARER "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim();
        }
    }
    trimmed
}

fn encode_base32_u128(mut value: u128) -> String {
    let mut out = [0u8; 26];
    for slot in out.iter_mut().rev() {
        *slot = BASE32_ALPHABET[(value & 31) as usize];
        value >>= 5;
    }
    out.iter().map(|byte| char::from(*byte)).collect()
}

fn decode_base32_u128(raw: &str) -> Option<u128> {
    if raw.len() != 26 {
        return None;
    }
    let mut value = 0u128;
    for (index, byte) in raw.bytes().enumerate() {
        let digit = BASE32_ALPHABET.iter().position(|candidate| *candidate == byte)? as u128;
        if index == 0 && digit > 7 {
            return None;
        }
        value = (value << 5) | digit;
    }
    Some(value)
}

fn encode_base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    out.iter().map(|byte| char::from(*byte)).collect()
}

fn decode_base36(raw: &str) -> Option<u64> {
    if raw.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for byte in raw.bytes() {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'z' => byte - b'a' + 10,
            _ => return None,
        };
        value = value.checked_mul(36)?.checked_add(u64::from(digit))?;
    }
    Some(value)
}

fn parse_hex_tag(raw: &str, expected_bytes: usize) -> Option<Vec<u8>> {
    if raw.len() != expected_bytes * 2 {
        return None;
    }
    let mut tag = Vec::with_capacity(expected_bytes);
    for pair in raw.as_bytes().chunks_exact(2) {
        let high = hex_digit(pair[0])?;
        let low = hex_digit(pair[1])?;
        tag.push((high << 4) | low);
    }
    Some(tag)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn map_jwt_error(error: jsonwebtoken::errors::Error) -> CoreError {
    match error.kind() {
        ErrorKind::ExpiredSignature => CoreError::ExpiredToken,
        _ => CoreError::InvalidToken,
    }
}

fn role_and_seat(role: TokenRole, seat: Option<usize>) -> Result<(TokenRole, Option<SeatId>), CoreError> {
    match role {
        TokenRole::Seat => {
            let seat = seat.ok_or(CoreError::InvalidToken)?;
            Ok((role, Some(SeatId::from_index(seat))))
        }
        TokenRole::Spectator | TokenRole::Admin => match seat {
            Some(_) => Err(CoreError::InvalidToken),
            None => Ok((role, None)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> Vec<u8> { b"test-signing-secret".to_vec() }

    fn signer_with_ttl(ttl_seconds: i64) -> TokenSigner {
        TokenSigner::new(TokenConfig::new(DEFAULT_ISSUER, secret(), Duration::seconds(ttl_seconds)))
    }

    fn signer() -> TokenSigner { signer_with_ttl(600) }

    fn raw_claims(game_id: GameId, role: TokenRole, seat: Option<SeatId>) -> RawClaims {
        let issued_at = Utc::now().timestamp();
        RawClaims {
            iss: DEFAULT_ISSUER.to_owned(),
            game_id: game_id.to_string(),
            role,
            seat: seat.map(SeatId::index),
            iat: issued_at,
            exp: issued_at + 600,
            jti: "test-token".to_owned(),
        }
    }

    #[test]
    fn issues_and_verifies_seat_token() {
        let game_id = GameId::new();
        let seat = SeatId::from_index(2);
        let signer = signer();

        let token = signer.issue_seat(game_id, seat).unwrap();
        let claims = signer.verify(token.as_token()).unwrap();

        assert_eq!(claims.issuer, DEFAULT_ISSUER);
        assert_eq!(claims.game_id, game_id);
        assert_eq!(claims.role, TokenRole::Seat);
        assert_eq!(claims.seat, Some(seat));
        assert!(claims.expires_at > claims.issued_at);
        assert!(!claims.token_id.is_empty());
        assert_eq!(claims.seat_scope().unwrap(), SeatScope::new(game_id, seat));
    }

    #[test]
    fn issues_and_verifies_spectator_and_admin_tokens() {
        let game_id = GameId::new();
        let signer = signer();

        let spectator = signer.issue_spectator(game_id).unwrap();
        let spectator_claims = signer.verify(spectator.as_token()).unwrap();
        assert_eq!(spectator_claims.role, TokenRole::Spectator);
        assert_eq!(spectator_claims.seat, None);
        assert_eq!(spectator_claims.seat_scope().unwrap_err(), CoreError::WrongTokenScope);

        let admin = signer.issue_admin(game_id).unwrap();
        let admin_claims = signer.verify(admin.as_token()).unwrap();
        assert_eq!(admin_claims.role, TokenRole::Admin);
        assert_eq!(admin_claims.seat, None);
    }

    #[test]
    fn rejects_tokens_for_another_game() {
        let game_id = GameId::new();
        let other_game = GameId::new();
        let seat = SeatId::from_index(0);
        let signer = signer();
        let token = signer.issue_seat(game_id, seat).unwrap();

        assert_eq!(
            signer.verify_for_game(token.as_token(), other_game).unwrap_err(),
            CoreError::WrongTokenScope
        );
        assert_eq!(
            signer.verify_seat_for_game(&token, other_game).unwrap_err(),
            CoreError::WrongTokenScope
        );
        assert_eq!(
            signer.verify_seat_for_game(&token, game_id).unwrap(),
            SeatScope::new(game_id, seat)
        );
    }

    #[test]
    fn rejects_expired_token() {
        let signer = signer_with_ttl(-10);
        let game_id = GameId::new();
        let token = signer.issue_seat(game_id, SeatId::from_index(0)).unwrap();

        assert_eq!(signer.verify(token.as_token()).unwrap_err(), CoreError::ExpiredToken);
    }

    #[test]
    fn rejects_wrong_secret_and_tampering() {
        let game_id = GameId::new();
        let signer = signer();
        let other = TokenSigner::new(TokenConfig::new(
            DEFAULT_ISSUER,
            b"different-secret".to_vec(),
            Duration::seconds(600),
        ));

        let token = other.issue_seat(game_id, SeatId::from_index(0)).unwrap();
        assert_eq!(signer.verify(token.as_token()).unwrap_err(), CoreError::InvalidToken);

        let mut tampered = token.as_str().to_owned();
        tampered.push('x');
        assert_eq!(signer.verify(&Token::new(tampered)).unwrap_err(), CoreError::InvalidToken);
    }

    #[test]
    fn rejects_wrong_issuer() {
        let game_id = GameId::new();
        let expected = signer();
        let other = TokenSigner::new(TokenConfig::new("someone-else", secret(), Duration::seconds(600)));

        let token = other.issue_seat(game_id, SeatId::from_index(0)).unwrap();
        assert_eq!(expected.verify(token.as_token()).unwrap_err(), CoreError::InvalidToken);
    }

    #[test]
    fn rejects_wrong_algorithm() {
        let signer = signer();
        let game_id = GameId::new();
        let claims = raw_claims(game_id, TokenRole::Seat, Some(SeatId::from_index(0)));
        let token = encode(&Header::new(Algorithm::HS512), &claims, &EncodingKey::from_secret(&secret())).unwrap();

        assert_eq!(signer.verify(&Token::new(token)).unwrap_err(), CoreError::InvalidToken);
    }

    #[test]
    fn rejects_seat_token_missing_seat_claim() {
        let signer = signer();
        let game_id = GameId::new();
        let claims = raw_claims(game_id, TokenRole::Seat, None);
        let token = encode(&Header::new(Algorithm::HS256), &claims, &EncodingKey::from_secret(&secret())).unwrap();

        assert_eq!(signer.verify(&Token::new(token)).unwrap_err(), CoreError::InvalidToken);
    }

    #[test]
    fn rejects_non_seat_tokens_for_seat_operations() {
        let signer = signer();
        let game_id = GameId::new();

        let spectator = signer.issue_spectator(game_id).unwrap();
        let spectator_as_seat = SeatToken::new(spectator.as_str());
        assert_eq!(
            signer.verify_seat_scope(&spectator_as_seat).unwrap_err(),
            CoreError::WrongTokenScope
        );

        let admin = signer.issue_admin(game_id).unwrap();
        let admin_as_seat = SeatToken::new(admin.as_str());
        assert_eq!(
            signer.verify_seat_scope(&admin_as_seat).unwrap_err(),
            CoreError::WrongTokenScope
        );
    }

    #[test]
    fn issues_and_verifies_compact_seat_handles() {
        let game_id = GameId::new();
        let seat = SeatId::from_index(2);
        let signer = signer();

        let handle = signer.issue_seat_handle(game_id, seat).unwrap();
        assert!(handle.as_str().starts_with("ak2."));
        assert!(handle.as_str().len() < 96);
        assert_eq!(handle.as_str().split('.').nth(4).map(str::len), Some(32));
        let claims = signer.verify(&Token::new(handle.as_str())).unwrap();
        assert_eq!(claims.game_id, game_id);
        assert_eq!(claims.role, TokenRole::Seat);
        assert_eq!(claims.seat, Some(seat));
        assert_eq!(claims.seat_scope().unwrap(), SeatScope::new(game_id, seat));

        let wrapped = Token::new(format!("  \"Bearer {}\"  ", handle.as_str()));
        assert_eq!(
            signer.verify(&wrapped).unwrap().seat_scope().unwrap(),
            SeatScope::new(game_id, seat)
        );
    }

    #[test]
    fn accepts_legacy_short_tag_seat_handles() {
        let game_id = GameId::new();
        let seat = SeatId::from_index(1);
        let signer = signer();
        let expires_at = Utc::now().timestamp() + 600;
        let game = encode_base32_u128(game_id.as_uuid().as_u128());
        let expires = encode_base36(u64::try_from(expires_at).unwrap());
        let mut mac = Hmac::<Sha256>::new_from_slice(&secret()).unwrap();
        mac.update(format!("ak1-seat|{DEFAULT_ISSUER}|{}|{}|{}", game_id, seat.index(), expires_at).as_bytes());
        let digest = mac.finalize().into_bytes();
        let tag: String = digest.iter().take(4).map(|byte| format!("{byte:02x}")).collect();
        let legacy = format!("ak1.{game}.{}.{expires}.{tag}", seat.index());
        let claims = signer.verify(&Token::new(legacy)).unwrap();
        assert_eq!(claims.seat_scope().unwrap(), SeatScope::new(game_id, seat));
    }

    #[test]
    fn rejects_tampered_and_expired_seat_handles() {
        let game_id = GameId::new();
        let seat = SeatId::from_index(0);
        let signer = signer();
        let handle = signer.issue_seat_handle(game_id, seat).unwrap();

        let mut tampered = handle.as_str().to_owned();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        assert_eq!(signer.verify(&Token::new(tampered)).unwrap_err(), CoreError::InvalidToken);

        let expired = signer_with_ttl(-10).issue_seat_handle(game_id, seat).unwrap();
        assert_eq!(
            signer.verify(&Token::new(expired.as_str())).unwrap_err(),
            CoreError::ExpiredToken
        );
    }

    #[test]
    fn debug_output_redacts_tokens_and_secrets() {
        let signer = signer();
        let token = signer.issue_seat(GameId::new(), SeatId::from_index(0)).unwrap();

        let token_debug = format!("{token:?}");
        assert_eq!(token_debug, "SeatToken(<redacted>)");
        assert!(!token_debug.contains(token.as_str()));

        let config_debug = format!("{:?}", signer.config());
        assert!(config_debug.contains("<redacted>"));
        assert!(!config_debug.contains("test-signing-secret"));
    }
}
