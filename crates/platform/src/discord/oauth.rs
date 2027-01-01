//! Discord OAuth2 public-client PKCE token exchange, refresh, revoke and
//! optional RAM-only avatar downloads. Never sends a client secret and never
//! follows HTTP redirects.

use std::{
    fmt,
    io::Read,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::live::Picture;

const TOKEN_URL: &str = "https://discord.com/api/oauth2/token";
const REVOKE_URL: &str = "https://discord.com/api/oauth2/token/revoke";
const MAX_AVATAR_BYTES: u64 = 1024 * 1024;
const AVATAR_SIZE: u32 = 128;

/// Stored exclusively in the OS credential store (Credential Manager / Keychain).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix epoch seconds when `access_token` expires.
    pub expires_at: u64,
    #[serde(default)]
    pub scope: String,
}

impl fmt::Debug for TokenBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenBundle")
            .field("access_token", &"<redacted>")
            .field("has_refresh", &self.refresh_token.is_some())
            .field("expires_at", &self.expires_at)
            .field("scope", &self.scope)
            .finish()
    }
}

impl TokenBundle {
    pub fn expires_soon(&self, now_secs: u64) -> bool {
        self.expires_at <= now_secs.saturating_add(60)
    }
}

/// Validates a scope string returned by OAuth2 when present.
pub fn has_scopes(scope: &str, required: &[&str]) -> bool {
    let trimmed = scope.trim();
    if trimmed.is_empty() {
        return true;
    }
    let granted: Vec<&str> = trimmed.split_whitespace().collect();
    required.iter().all(|req| granted.contains(req))
}
/// Abstracts the OS credential store so `crates/platform` stays testable and
/// independent of `keyring`.
pub trait TokenStore: Send + Sync {
    fn read(&self) -> Option<TokenBundle>;
    fn write(&self, tokens: &TokenBundle) -> bool;
    fn delete(&self);
}

#[derive(Debug, PartialEq, Eq)]
pub enum OAuthError {
    InvalidGrant,
    InvalidClient,
    RedirectMismatch,
    Network,
    Other(&'static str),
}

impl OAuthError {
    pub fn key(&self) -> &'static str {
        match self {
            Self::InvalidGrant => "error.discordNeedsAuth",
            Self::InvalidClient => "error.discordInvalidClient",
            Self::RedirectMismatch => "error.discordRedirect",
            Self::Network => "error.discordNetwork",
            Self::Other(k) => k,
        }
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(u16, Value), OAuthError> {
    let mut res =
        agent(10).post(url).send_form(form.iter().copied()).map_err(|_| OAuthError::Network)?;
    let status = res.status().as_u16();
    let mut body = String::new();
    res.body_mut().as_reader().read_to_string(&mut body).map_err(|_| OAuthError::Network)?;
    let json = serde_json::from_str(&body).unwrap_or(Value::Null);
    Ok((status, json))
}

fn parse_error(status: u16, json: &Value) -> OAuthError {
    let err = json.get("error").and_then(Value::as_str).unwrap_or("");
    let desc = json.get("error_description").and_then(Value::as_str).unwrap_or("");
    match err {
        "invalid_grant" => OAuthError::InvalidGrant,
        "invalid_client" => OAuthError::InvalidClient,
        _ if desc.contains("redirect_uri") => OAuthError::RedirectMismatch,
        _ if status >= 500 => OAuthError::Network,
        _ => OAuthError::Other("error.discordAuth"),
    }
}

fn parse_tokens(json: &Value, fallback_refresh: Option<&str>) -> Result<TokenBundle, OAuthError> {
    let access_token = json
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(OAuthError::Other("error.discordAuth"))?
        .to_string();
    let refresh_token = json
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| fallback_refresh.map(str::to_string));
    let expires_in = json.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
    let scope = json.get("scope").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(TokenBundle {
        access_token,
        refresh_token,
        expires_at: now_secs().saturating_add(expires_in),
        scope,
    })
}

/// Exchanges a PKCE authorization code from IPC `AUTHORIZE` without a client secret.
pub fn exchange_code(
    client_id: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenBundle, OAuthError> {
    let (status, json) = post_form(
        TOKEN_URL,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("code_verifier", verifier),
        ],
    )?;
    if status != 200 {
        return Err(parse_error(status, &json));
    }
    parse_tokens(&json, None)
}

/// Refreshes a public-client token without a client secret.
pub fn refresh(client_id: &str, refresh_token: &str) -> Result<TokenBundle, OAuthError> {
    let (status, json) = post_form(
        TOKEN_URL,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
        ],
    )?;
    if status != 200 {
        return Err(parse_error(status, &json));
    }
    parse_tokens(&json, Some(refresh_token))
}

/// Revokes the token pair on disconnect. Best-effort: caller still clears the vault.
pub fn revoke(client_id: &str, token: &str) -> Result<(), OAuthError> {
    let (status, json) = post_form(REVOKE_URL, &[("token", token), ("client_id", client_id)])?;
    if status == 200 { Ok(()) } else { Err(parse_error(status, &json)) }
}

fn valid_cdn_host(host: &str) -> bool {
    matches!(host, "cdn.discordapp.com" | "media.discordapp.net")
}

/// Downloads a member avatar strictly from Discord's CDN into RAM only.
pub fn download_avatar(cdn_host: &str, user_id: &str, hash: &str) -> Option<Arc<Picture>> {
    if !valid_cdn_host(cdn_host)
        || user_id.is_empty()
        || !user_id.chars().all(|c| c.is_ascii_digit())
        || hash.is_empty()
        || !hash.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let url = format!("https://{cdn_host}/avatars/{user_id}/{hash}.png?size={AVATAR_SIZE}");
    let mut res = agent(5).get(&url).call().ok()?;
    if res.status().as_u16() != 200 {
        return None;
    }
    let mut bytes = Vec::new();
    res.body_mut().as_reader().take(MAX_AVATAR_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_AVATAR_BYTES {
        return None;
    }
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(AVATAR_SIZE, AVATAR_SIZE).to_rgba8();
    Some(Arc::new(Picture { width: img.width(), height: img.height(), rgba: img.into_raw() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn token_debug_redacts_secrets() {
        let bundle = TokenBundle {
            access_token: "super-secret-access".into(),
            refresh_token: Some("super-secret-refresh".into()),
            expires_at: 123,
            scope: "rpc".into(),
        };
        let text = format!("{bundle:?}");
        assert!(!text.contains("super-secret"));
        assert!(text.contains("<redacted>"));
    }

    #[test]
    fn parses_tokens_and_oauth_errors() {
        let ok = json!({
            "access_token": "tok",
            "refresh_token": "ref",
            "expires_in": 604800,
            "scope": "identify rpc"
        });
        let parsed = parse_tokens(&ok, None).unwrap();
        assert_eq!(parsed.access_token, "tok");
        assert_eq!(parsed.refresh_token.as_deref(), Some("ref"));
        assert!(!parsed.expires_soon(now_secs()));

        assert_eq!(
            parse_error(400, &json!({ "error": "invalid_grant" })),
            OAuthError::InvalidGrant
        );
        assert_eq!(
            parse_error(401, &json!({ "error": "invalid_client" })),
            OAuthError::InvalidClient
        );
        assert_eq!(
            parse_error(
                400,
                &json!({ "error": "invalid_request", "error_description": "Invalid redirect_uri" })
            ),
            OAuthError::RedirectMismatch
        );
    }

    #[test]
    fn rejects_unsafe_avatar_hosts_and_ids() {
        assert!(!valid_cdn_host("evil.example.com"));
        assert!(valid_cdn_host("cdn.discordapp.com"));
        assert!(download_avatar("evil.example.com", "123", "abc").is_none());
        assert!(download_avatar("cdn.discordapp.com", "../etc", "abc").is_none());
        assert!(download_avatar("cdn.discordapp.com", "123", "a/b").is_none());
    }

    #[test]
    fn validates_returned_oauth_scopes() {
        let req = ["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
        assert!(has_scopes("identify rpc rpc.voice.read rpc.voice.write", &req));
        assert!(has_scopes("", &req));
        assert!(!has_scopes("identify rpc", &req));
    }
}
