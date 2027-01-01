use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{Ane, FoundationError, FoundationResult, NetworkRequest};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobloxAccountProfile {
    pub user_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub created_at: Option<u64>,
    pub added_at: u64,
    #[serde(default)]
    pub credential_state: AccountCredentialState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AccountCredentialState {
    #[default]
    Ready,
    ReauthenticationRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RobloxOAuthUserInfo {
    pub sub: String,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub picture: Option<String>,
    #[serde(default)]
    pub created_at: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSessionTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_unix: Option<u64>,
}

impl std::fmt::Debug for AccountSessionTokens {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AccountSessionTokens")
            .field("access_token", &"<redacted>")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<redacted>"),
            )
            .field("expires_at_unix", &self.expires_at_unix)
            .finish()
    }
}

pub struct RobloxOAuthAttempt {
    authorization_url: String,
    redirect_uri: String,
    state: String,
    code_verifier: String,
}

impl RobloxOAuthAttempt {
    pub fn authorization_url(&self) -> &str {
        &self.authorization_url
    }

    pub fn validate_redirect(&self, redirected_url: &str) -> FoundationResult<()> {
        validate_callback_state(self, redirected_url)
    }
}

pub struct RobloxOAuthClient {
    network: Ane,
    client_id: String,
    redirect_uri: String,
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct AccountIndex {
    accounts: HashMap<String, RobloxAccountProfile>,
    selected_user_id: Option<String>,
}

/// Stores public account metadata in a recoverable JSON index and OAuth tokens
/// in the Windows Credential Manager. OAuth credentials are never serialized
/// into the account index or emitted in errors.
pub struct AccountStore {
    index_path: PathBuf,
    index: Mutex<AccountIndex>,
    refresh_lock: tokio::sync::Mutex<()>,
}

impl AccountStore {
    pub fn open(path: impl Into<PathBuf>) -> FoundationResult<Self> {
        let index_path = path.into();
        let index = load_index(&index_path)?;
        Ok(Self {
            index_path,
            index: Mutex::new(index),
            refresh_lock: tokio::sync::Mutex::new(()),
        })
    }

    pub fn accounts(&self) -> Vec<RobloxAccountProfile> {
        let index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        let mut accounts: Vec<_> = index.accounts.values().cloned().collect();
        accounts.sort_by(|left, right| {
            left.username
                .to_lowercase()
                .cmp(&right.username.to_lowercase())
        });
        accounts
    }

    pub fn selected_account(&self) -> Option<RobloxAccountProfile> {
        let index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        index
            .selected_user_id
            .as_ref()
            .and_then(|id| index.accounts.get(id))
            .cloned()
    }

    /// Adds an identity returned by Roblox's official OAuth userinfo endpoint.
    /// Open Cloud OAuth tokens authorize Open Cloud resources; they do not
    /// authenticate or switch the Roblox Player session.
    pub fn add_authenticated_account(
        &self,
        user_info: RobloxOAuthUserInfo,
        tokens: AccountSessionTokens,
    ) -> FoundationResult<RobloxAccountProfile> {
        let user_id = user_info.sub.trim();
        let username = user_info
            .preferred_username
            .as_deref()
            .or(user_info.name.as_deref())
            .unwrap_or_default()
            .trim();
        let display_name = user_info
            .nickname
            .as_deref()
            .or(user_info.name.as_deref())
            .unwrap_or(username)
            .trim();
        if user_id.is_empty()
            || !user_id.chars().all(|character| character.is_ascii_digit())
            || username.is_empty()
            || tokens.access_token.trim().is_empty()
        {
            return Err(FoundationError::Account(
                "Roblox account identity or OAuth access token is incomplete".into(),
            ));
        }

        let profile = RobloxAccountProfile {
            user_id: user_id.to_owned(),
            username: username.to_owned(),
            display_name: display_name.to_owned(),
            avatar_url: user_info.picture,
            created_at: user_info.created_at,
            added_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            credential_state: AccountCredentialState::Ready,
        };
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        let old_tokens = self.tokens(user_id).ok();
        let previous = index.clone();
        save_tokens(user_id, &tokens)?;
        index.accounts.insert(user_id.to_owned(), profile.clone());
        if index.selected_user_id.is_none() {
            index.selected_user_id = Some(user_id.to_owned());
        }
        if let Err(error) = persist_index(&self.index_path, &index) {
            *index = previous;
            if let Some(old_tokens) = old_tokens {
                let _ = save_tokens(user_id, &old_tokens);
            } else {
                let _ = delete_tokens(user_id);
            }
            return Err(error);
        }
        Ok(profile)
    }

    pub fn tokens(&self, user_id: &str) -> FoundationResult<AccountSessionTokens> {
        let raw = read_secret(&credential_target(user_id))?;
        serde_json::from_slice(&raw).map_err(|_| {
            FoundationError::Account("saved Roblox OAuth credential is invalid".into())
        })
    }

    pub async fn refresh_account_tokens(
        &self,
        user_id: &str,
        oauth: &RobloxOAuthClient,
    ) -> FoundationResult<AccountSessionTokens> {
        let _refresh_guard = self.refresh_lock.lock().await;
        let current = self.tokens(user_id)?;
        let refresh_token = current.refresh_token.as_deref().ok_or_else(|| {
            FoundationError::Account("saved account has no OAuth refresh token".into())
        })?;
        let updated = match oauth.refresh(refresh_token).await {
            Ok(updated) => updated,
            Err(error) => {
                let requires_reauthentication = requires_reauthentication(&error);
                if requires_reauthentication {
                    let mut index = self
                        .index
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let previous = index.clone();
                    if let Some(profile) = index.accounts.get_mut(user_id) {
                        profile.credential_state = AccountCredentialState::ReauthenticationRequired;
                        if let Err(persist_error) = persist_index(&self.index_path, &index) {
                            *index = previous;
                            return Err(persist_error);
                        }
                    }
                }
                return Err(error);
            }
        };
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        let previous = index.clone();
        let profile = index.accounts.get_mut(user_id).ok_or_else(|| {
            FoundationError::Account("Roblox account was removed during token refresh".into())
        })?;
        save_tokens(user_id, &updated)?;
        profile.credential_state = AccountCredentialState::Ready;
        if let Err(error) = persist_index(&self.index_path, &index) {
            *index = previous;
            let _ = save_tokens(user_id, &current);
            return Err(error);
        }
        Ok(updated)
    }

    pub async fn valid_tokens(
        &self,
        user_id: &str,
        oauth: &RobloxOAuthClient,
    ) -> FoundationResult<AccountSessionTokens> {
        let tokens = self.tokens(user_id)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let refresh_soon = tokens
            .expires_at_unix
            .is_some_and(|expires| expires <= now.saturating_add(60));
        if refresh_soon {
            self.refresh_account_tokens(user_id, oauth).await
        } else {
            Ok(tokens)
        }
    }

    pub fn remove_account(&self, user_id: &str) -> FoundationResult<()> {
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        if !index.accounts.contains_key(user_id) {
            return Err(FoundationError::Account(
                "Roblox account was not found".into(),
            ));
        }
        let old_tokens = match self.tokens(user_id) {
            Ok(tokens) => Some(tokens),
            Err(FoundationError::Account(message))
                if message == "saved Roblox OAuth credential was not found" =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        delete_tokens(user_id)?;
        let previous = index.clone();
        index.accounts.remove(user_id);
        if index.selected_user_id.as_deref() == Some(user_id) {
            index.selected_user_id = index.accounts.keys().next().cloned();
        }
        if let Err(error) = persist_index(&self.index_path, &index) {
            *index = previous;
            if let Some(old_tokens) = old_tokens {
                let _ = save_tokens(user_id, &old_tokens);
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn select_account(&self, user_id: &str) -> FoundationResult<()> {
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        if !index.accounts.contains_key(user_id) {
            return Err(FoundationError::Account(
                "Roblox account was not found".into(),
            ));
        }
        let previous = index.selected_user_id.clone();
        index.selected_user_id = Some(user_id.to_owned());
        if let Err(error) = persist_index(&self.index_path, &index) {
            index.selected_user_id = previous;
            return Err(error);
        }
        Ok(())
    }
}

impl RobloxOAuthClient {
    pub fn new(
        network: Ane,
        client_id: impl Into<String>,
        redirect_uri: impl Into<String>,
    ) -> FoundationResult<Self> {
        let client_id = client_id.into();
        let redirect_uri = redirect_uri.into();
        let redirect = reqwest::Url::parse(&redirect_uri).map_err(|error| {
            FoundationError::Account(format!("invalid Roblox OAuth redirect URI: {error}"))
        })?;
        let local_http = redirect.scheme() == "http"
            && matches!(redirect.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if client_id.trim().is_empty()
            || (redirect.scheme() != "https" && !local_http)
            || redirect.host_str().is_none()
            || !redirect.username().is_empty()
            || redirect.password().is_some()
            || redirect.fragment().is_some()
        {
            return Err(FoundationError::Account(
                "OAuth requires a client ID and an HTTPS redirect URI (localhost HTTP is allowed)"
                    .into(),
            ));
        }
        Ok(Self {
            network,
            client_id,
            redirect_uri,
        })
    }

    /// Starts the user-consented Roblox OAuth authorization-code flow with
    /// PKCE. The UI should open the returned URL and keep this attempt in
    /// memory until it receives the redirect.
    pub fn begin_authorization(&self) -> FoundationResult<RobloxOAuthAttempt> {
        let state = base64_url(&secure_random(32)?);
        let code_verifier = base64_url(&secure_random(48)?);
        let challenge = base64_url(&Sha256::digest(code_verifier.as_bytes()));
        let mut url = reqwest::Url::parse("https://apis.roblox.com/oauth/v1/authorize")
            .expect("static Roblox OAuth endpoint is a valid URL");
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("scope", "openid profile")
            .append_pair("response_type", "code")
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        Ok(RobloxOAuthAttempt {
            authorization_url: url.to_string(),
            redirect_uri: self.redirect_uri.clone(),
            state,
            code_verifier,
        })
    }

    pub async fn complete_authorization(
        &self,
        attempt: RobloxOAuthAttempt,
        redirected_url: &str,
    ) -> FoundationResult<(RobloxOAuthUserInfo, AccountSessionTokens)> {
        let code = callback_code(&attempt, redirected_url)?;
        let form = form_encode(&[
            ("grant_type", "authorization_code"),
            ("client_id", &self.client_id),
            ("code", &code),
            ("code_verifier", &attempt.code_verifier),
            ("redirect_uri", &attempt.redirect_uri),
        ]);
        let mut request =
            NetworkRequest::post("https://apis.roblox.com/oauth/v1/token", form.into_bytes())?;
        request = request.header("content-type", "application/x-www-form-urlencoded");
        let response = self
            .network
            .request(request, tokio_util::sync::CancellationToken::new(), None)
            .await?;
        if !response.status.is_success() {
            return Err(FoundationError::Account(format!(
                "Roblox OAuth token exchange returned HTTP {}",
                response.status
            )));
        }
        let token: OAuthTokenResponse = serde_json::from_slice(&response.bytes).map_err(|_| {
            FoundationError::Account("Roblox OAuth token response was invalid".into())
        })?;
        if token.access_token.is_empty() {
            return Err(FoundationError::Account(
                "Roblox OAuth returned an empty access token".into(),
            ));
        }
        let tokens = AccountSessionTokens {
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            expires_at_unix: token.expires_in.map(|seconds| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
                    .saturating_add(seconds)
            }),
        };
        let user_info = self.user_info(&tokens.access_token).await?;
        Ok((user_info, tokens))
    }

    pub async fn refresh(&self, refresh_token: &str) -> FoundationResult<AccountSessionTokens> {
        let form = form_encode(&[
            ("grant_type", "refresh_token"),
            ("client_id", &self.client_id),
            ("refresh_token", refresh_token),
        ]);
        let mut request =
            NetworkRequest::post("https://apis.roblox.com/oauth/v1/token", form.into_bytes())?;
        request = request.header("content-type", "application/x-www-form-urlencoded");
        let response = self
            .network
            .request(request, tokio_util::sync::CancellationToken::new(), None)
            .await?;
        if !response.status.is_success() {
            return Err(FoundationError::Account(format!(
                "Roblox OAuth token refresh returned HTTP {}",
                response.status
            )));
        }
        let token: OAuthTokenResponse = serde_json::from_slice(&response.bytes).map_err(|_| {
            FoundationError::Account("Roblox OAuth refresh response was invalid".into())
        })?;
        if token.access_token.trim().is_empty() {
            return Err(FoundationError::Account(
                "Roblox OAuth returned an empty access token during refresh".into(),
            ));
        }
        Ok(AccountSessionTokens {
            access_token: token.access_token,
            refresh_token: token
                .refresh_token
                .or_else(|| Some(refresh_token.to_owned())),
            expires_at_unix: token.expires_in.map(|seconds| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
                    .saturating_add(seconds)
            }),
        })
    }

    async fn user_info(&self, access_token: &str) -> FoundationResult<RobloxOAuthUserInfo> {
        let request = NetworkRequest::get("https://apis.roblox.com/oauth/v1/userinfo")?
            .header("authorization", format!("Bearer {access_token}"));
        let response = self
            .network
            .request(request, tokio_util::sync::CancellationToken::new(), None)
            .await?;
        if !response.status.is_success() {
            return Err(FoundationError::Account(format!(
                "Roblox user information request returned HTTP {}",
                response.status
            )));
        }
        serde_json::from_slice(&response.bytes).map_err(|_| {
            FoundationError::Account("Roblox user information response was invalid".into())
        })
    }
}

fn callback_code(attempt: &RobloxOAuthAttempt, redirected_url: &str) -> FoundationResult<String> {
    validate_callback_state(attempt, redirected_url)?;
    let redirect = reqwest::Url::parse(redirected_url)
        .map_err(|_| FoundationError::Account("invalid OAuth callback URL".into()))?;
    let mut code = None;
    let mut failed = false;
    for (key, value) in redirect.query_pairs() {
        match key.as_ref() {
            "code" => {
                if code.replace(value.into_owned()).is_some() {
                    return Err(FoundationError::Account(
                        "OAuth callback contained duplicate parameters".into(),
                    ));
                }
            }
            "error" => failed = true,
            _ => {}
        }
    }
    if failed {
        return Err(FoundationError::Account(
            "Roblox OAuth authorization was declined or failed".into(),
        ));
    }
    code.filter(|code| !code.trim().is_empty()).ok_or_else(|| {
        FoundationError::Account("OAuth callback did not contain an authorization code".into())
    })
}

fn validate_callback_state(
    attempt: &RobloxOAuthAttempt,
    redirected_url: &str,
) -> FoundationResult<()> {
    let redirect = reqwest::Url::parse(redirected_url)
        .map_err(|_| FoundationError::Account("invalid OAuth callback URL".into()))?;
    let configured_redirect = reqwest::Url::parse(&attempt.redirect_uri)
        .map_err(|_| FoundationError::Account("invalid configured OAuth redirect URI".into()))?;
    if redirect.origin().ascii_serialization() != configured_redirect.origin().ascii_serialization()
        || redirect.path() != configured_redirect.path()
        || !redirect.username().is_empty()
        || redirect.password().is_some()
        || redirect.fragment().is_some()
    {
        return Err(FoundationError::Account(
            "OAuth callback did not match the configured redirect URI".into(),
        ));
    }
    let mut state = None;
    for (key, value) in redirect.query_pairs() {
        if key == "state" && state.replace(value.into_owned()).is_some() {
            return Err(FoundationError::Account(
                "OAuth callback contained duplicate state parameters".into(),
            ));
        }
    }
    if state.as_deref() != Some(attempt.state.as_str()) {
        return Err(FoundationError::Account(
            "OAuth state did not match; authorization was rejected".into(),
        ));
    }
    Ok(())
}

fn form_encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn base64_url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut result = String::new();
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        result.push(TABLE[(first >> 2) as usize] as char);
        result.push(TABLE[(((first & 3) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            result.push(TABLE[(((second & 15) << 2) | (third >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            result.push(TABLE[(third & 63) as usize] as char);
        }
    }
    result
}

#[cfg(target_os = "windows")]
fn secure_random(size: usize) -> FoundationResult<Vec<u8>> {
    #[link(name = "Bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut std::ffi::c_void,
            buffer: *mut u8,
            size: u32,
            flags: u32,
        ) -> i32;
    }
    let mut bytes = vec![0; size];
    let status =
        unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), size as u32, 2) };
    if status < 0 {
        return Err(FoundationError::Account(
            "Windows could not generate OAuth security values".into(),
        ));
    }
    Ok(bytes)
}

#[cfg(not(target_os = "windows"))]
fn secure_random(_: usize) -> FoundationResult<Vec<u8>> {
    Err(FoundationError::Account(
        "secure OAuth account authorization is currently supported only on Windows".into(),
    ))
}

fn load_index(path: &Path) -> FoundationResult<AccountIndex> {
    match fs::read(path) {
        Ok(data) => match serde_json::from_slice(&data) {
            Ok(index) => Ok(index),
            Err(primary_error) => {
                let backup = path.with_extension("json.bak");
                match fs::read(&backup)
                    .ok()
                    .and_then(|data| serde_json::from_slice(&data).ok())
                {
                    Some(index) => {
                        fs::copy(backup, path).map_err(|error| {
                            FoundationError::Account(format!(
                                "could not restore account index backup: {error}"
                            ))
                        })?;
                        Ok(index)
                    }
                    None => Err(FoundationError::Account(format!(
                        "could not parse account index: {primary_error}"
                    ))),
                }
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let backup = path.with_extension("json.bak");
            match fs::read(&backup) {
                Ok(data) => {
                    let index = serde_json::from_slice(&data).map_err(|parse_error| {
                        FoundationError::Account(format!(
                            "could not recover account index backup: {parse_error}"
                        ))
                    })?;
                    fs::copy(backup, path).map_err(|error| {
                        FoundationError::Account(format!(
                            "could not restore account index backup: {error}"
                        ))
                    })?;
                    Ok(index)
                }
                Err(backup_error) if backup_error.kind() == std::io::ErrorKind::NotFound => {
                    Ok(AccountIndex::default())
                }
                Err(backup_error) => Err(FoundationError::Account(format!(
                    "could not read account index after {error}: {backup_error}"
                ))),
            }
        }
        Err(error) => Err(FoundationError::Account(format!(
            "could not read account index: {error}"
        ))),
    }
}

fn persist_index(path: &Path, index: &AccountIndex) -> FoundationResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            FoundationError::Account(format!("could not create account directory: {error}"))
        })?;
    }
    let data = serde_json::to_vec_pretty(index).map_err(|error| {
        FoundationError::Account(format!("could not encode account index: {error}"))
    })?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&data)?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(FoundationError::Account(format!(
            "could not persist account index: {error}"
        )));
    }
    if path.exists() {
        if backup.exists() {
            fs::remove_file(&backup).map_err(|error| {
                FoundationError::Account(format!("could not clear account backup: {error}"))
            })?;
        }
        fs::rename(path, &backup).map_err(|error| {
            FoundationError::Account(format!("could not back up account index: {error}"))
        })?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        return Err(FoundationError::Account(format!(
            "could not replace account index: {error}"
        )));
    }
    Ok(())
}

fn credential_target(user_id: &str) -> String {
    format!("arcticStrap.RobloxOAuth.{user_id}")
}

fn requires_reauthentication(error: &FoundationError) -> bool {
    match error {
        FoundationError::HttpStatus { status, .. } => *status == 400 || *status == 401,
        FoundationError::Account(message) => {
            message.contains("HTTP 400") || message.contains("HTTP 401")
        }
        _ => false,
    }
}

fn save_tokens(user_id: &str, tokens: &AccountSessionTokens) -> FoundationResult<()> {
    let data = serde_json::to_vec(tokens).map_err(|error| {
        FoundationError::Account(format!("could not encode OAuth credential: {error}"))
    })?;
    write_secret(&credential_target(user_id), &data)
}

#[cfg(not(target_os = "windows"))]
fn write_secret(_: &str, _: &[u8]) -> FoundationResult<()> {
    Err(FoundationError::Account(
        "secure Roblox credential storage is available only on Windows".into(),
    ))
}

#[cfg(not(target_os = "windows"))]
fn read_secret(_: &str) -> FoundationResult<Vec<u8>> {
    Err(FoundationError::Account(
        "secure Roblox credential storage is available only on Windows".into(),
    ))
}

#[cfg(not(target_os = "windows"))]
fn delete_tokens(_: &str) -> FoundationResult<()> {
    Err(FoundationError::Account(
        "secure Roblox credential storage is available only on Windows".into(),
    ))
}

#[cfg(target_os = "windows")]
mod windows_credentials {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        kind: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        username: *mut u16,
    }

    #[link(name = "Advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            output: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    pub(super) fn write(target: &str, secret: &[u8]) -> FoundationResult<()> {
        let mut target_wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        let mut secret = secret.to_vec();
        let credential = CredentialW {
            flags: 0,
            kind: 1,
            target_name: target_wide.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written: FileTime { low: 0, high: 0 },
            credential_blob_size: secret.len().try_into().map_err(|_| {
                FoundationError::Account("OAuth credential is too large for Windows storage".into())
            })?,
            credential_blob: secret.as_mut_ptr(),
            persist: 2,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            username: std::ptr::null_mut(),
        };
        // The Windows Credential Manager copies the target and blob during this call.
        let success = unsafe { CredWriteW(&credential, 0) } != 0;
        if success {
            Ok(())
        } else {
            Err(FoundationError::Account(
                "Windows Credential Manager could not save the OAuth credential".into(),
            ))
        }
    }

    pub(super) fn read(target: &str) -> FoundationResult<Vec<u8>> {
        let target_wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        let mut credential = std::ptr::null_mut();
        let success = unsafe { CredReadW(target_wide.as_ptr(), 1, 0, &mut credential) } != 0;
        if !success || credential.is_null() {
            return Err(FoundationError::Account(
                "saved Roblox OAuth credential was not found".into(),
            ));
        }
        let credential_ref = unsafe { &*credential };
        let data = if credential_ref.credential_blob_size == 0
            || credential_ref.credential_blob.is_null()
        {
            Vec::new()
        } else {
            unsafe {
                std::slice::from_raw_parts(
                    credential_ref.credential_blob,
                    credential_ref.credential_blob_size as usize,
                )
                .to_vec()
            }
        };
        unsafe { CredFree(credential.cast()) };
        Ok(data)
    }

    pub(super) fn delete(target: &str) -> FoundationResult<()> {
        let target_wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        let success = unsafe { CredDeleteW(target_wide.as_ptr(), 1, 0) } != 0;
        if success {
            Ok(())
        } else if std::io::Error::last_os_error().raw_os_error() == Some(1168) {
            Ok(())
        } else {
            Err(FoundationError::Account(
                "Windows Credential Manager could not remove the OAuth credential".into(),
            ))
        }
    }
}

#[cfg(target_os = "windows")]
fn write_secret(target: &str, secret: &[u8]) -> FoundationResult<()> {
    windows_credentials::write(target, secret)
}

#[cfg(target_os = "windows")]
fn read_secret(target: &str) -> FoundationResult<Vec<u8>> {
    windows_credentials::read(target)
}

#[cfg(target_os = "windows")]
fn delete_tokens(user_id: &str) -> FoundationResult<()> {
    windows_credentials::delete(&credential_target(user_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_form_values_are_encoded() {
        assert_eq!(
            form_encode(&[("code", "a b+c"), ("state", "x/y")]),
            "code=a%20b%2Bc&state=x%2Fy"
        );
    }

    #[test]
    fn base64url_omits_padding_and_uses_url_alphabet() {
        assert_eq!(base64_url(b"f"), "Zg");
        assert_eq!(base64_url(b"fo"), "Zm8");
        assert_eq!(base64_url(b"foo"), "Zm9v");
    }

    #[test]
    fn account_token_debug_output_is_redacted() {
        let tokens = AccountSessionTokens {
            access_token: "access-secret".into(),
            refresh_token: Some("refresh-secret".into()),
            expires_at_unix: Some(10),
        };
        let debug = format!("{tokens:?}");
        assert!(!debug.contains("access-secret"));
        assert!(!debug.contains("refresh-secret"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn oauth_userinfo_maps_stable_id_and_public_names() {
        let info: RobloxOAuthUserInfo = serde_json::from_str(
            r#"{"sub":"123","preferred_username":"user","nickname":"Player","picture":null}"#,
        )
        .unwrap();
        assert_eq!(info.sub, "123");
        assert_eq!(info.preferred_username.as_deref(), Some("user"));
        assert_eq!(info.nickname.as_deref(), Some("Player"));
    }

    #[test]
    fn account_index_contains_only_public_profile_metadata() {
        let path = std::env::temp_dir().join(format!(
            "arcticstrap-account-index-{}.json",
            std::process::id()
        ));
        let mut index = AccountIndex::default();
        index.accounts.insert(
            "123".into(),
            RobloxAccountProfile {
                user_id: "123".into(),
                username: "user".into(),
                display_name: "Player".into(),
                avatar_url: None,
                created_at: None,
                added_at: 1,
                credential_state: AccountCredentialState::Ready,
            },
        );
        persist_index(&path, &index).unwrap();
        let stored = fs::read_to_string(&path).unwrap();
        assert!(!stored.contains("access_token"));
        assert!(!stored.contains("refresh_token"));
        assert_eq!(load_index(&path).unwrap().accounts.len(), 1);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("json.bak"));
    }

    #[test]
    fn selecting_account_updates_profile_without_authenticating_player() {
        let path = std::env::temp_dir().join(format!(
            "arcticstrap-account-select-{}.json",
            std::process::id()
        ));
        let profile = RobloxAccountProfile {
            user_id: "123".into(),
            username: "user".into(),
            display_name: "Player".into(),
            avatar_url: None,
            created_at: None,
            added_at: 1,
            credential_state: AccountCredentialState::Ready,
        };
        let index = AccountIndex {
            accounts: HashMap::from([("123".into(), profile)]),
            selected_user_id: None,
        };
        let store = AccountStore {
            index_path: path.clone(),
            index: Mutex::new(index),
            refresh_lock: tokio::sync::Mutex::new(()),
        };
        store.select_account("123").unwrap();
        assert_eq!(store.selected_account().unwrap().user_id, "123");
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("json.bak"));
    }

    #[test]
    fn invalid_token_http_responses_require_reauthentication() {
        assert!(requires_reauthentication(&FoundationError::HttpStatus {
            status: 401,
            url: "https://apis.roblox.com/oauth/v1/token".into(),
        }));
        assert!(requires_reauthentication(&FoundationError::HttpStatus {
            status: 400,
            url: "https://apis.roblox.com/oauth/v1/token".into(),
        }));
        assert!(!requires_reauthentication(&FoundationError::HttpStatus {
            status: 500,
            url: "https://apis.roblox.com/oauth/v1/token".into(),
        }));
    }

    #[test]
    fn oauth_callback_validation_requires_state_and_accepts_denial_redirects() {
        let attempt = RobloxOAuthAttempt {
            authorization_url: String::new(),
            redirect_uri: "http://127.0.0.1:43829/callback".into(),
            state: "expected-state".into(),
            code_verifier: "verifier".into(),
        };
        let denied = "http://127.0.0.1:43829/callback?error=access_denied&state=expected-state";

        assert!(attempt.validate_redirect(denied).is_ok());
        assert!(callback_code(&attempt, denied).is_err());
        assert!(attempt
            .validate_redirect("http://127.0.0.1:43829/callback?code=abc&state=other")
            .is_err());
        assert!(attempt
            .validate_redirect("http://127.0.0.1:43830/callback?code=abc&state=expected-state")
            .is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_credential_manager_round_trips_and_deletes_test_data() {
        let target = format!(
            "arcticStrap.Test.{}.{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let secret = b"arcticstrap credential manager test value";

        let round_trip = windows_credentials::write(&target, secret)
            .and_then(|()| windows_credentials::read(&target))
            .map(|stored| stored == secret);
        let deleted = windows_credentials::delete(&target);
        let deleted_again = windows_credentials::delete(&target);

        assert!(round_trip.is_ok_and(|matches| matches));
        assert!(deleted.is_ok());
        assert!(deleted_again.is_ok());
    }
}
