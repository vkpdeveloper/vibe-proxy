//! The management API calls the menu bar needs, typed to the fields it reads.
//!
//! Everything here is blocking and runs on the refresh thread, never the UI thread.

use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The same prefix the web app's `computeApiUrl` appends.
const PREFIX: &str = "/api/v8/management";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Totals {
    #[serde(default)]
    pub requests: i64,
    #[serde(default)]
    pub successful: i64,
    #[serde(default)]
    pub failed: i64,
    #[serde(default)]
    pub total_tokens: i64,
    #[serde(default)]
    pub estimated_usd: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Breakdown {
    pub key: String,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Daily {
    pub date: String,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct UsageReport {
    #[serde(default)]
    pub totals: Totals,
    #[serde(default)]
    pub by_provider_model: Vec<Breakdown>,
    #[serde(default)]
    pub daily: Vec<Daily>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ClientKey {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub masked_key: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub daily_limit_usd: f64,
    #[serde(default)]
    pub today_usd: f64,
    #[serde(default)]
    pub today_requests: i64,
    #[serde(default)]
    pub today_tokens: i64,
}

#[derive(Deserialize)]
struct ClientKeys {
    keys: Vec<ClientKey>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Window {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub remaining_percent: f64,
    #[serde(default)]
    pub known: bool,
    #[serde(default)]
    pub reset_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Capacity {
    #[serde(default)]
    pub fetched_at: Option<String>,
    #[serde(default)]
    pub windows: Vec<Window>,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Bucket {
    #[serde(default)]
    pub success: i64,
    #[serde(default)]
    pub failed: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Cooldown {
    #[serde(default)]
    pub remaining_seconds: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AccountClaims {
    pub chatgpt_account_id: Option<String>,
}

/// Only read the chosen display name. Filenames and project IDs can contain
/// an email, and `account` can contain an API key.
#[derive(Clone, Debug, Deserialize)]
pub struct Credential {
    #[serde(default)]
    pub auth_index: String,
    #[serde(default)]
    pub id_token: Option<AccountClaims>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    account_name: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub unavailable: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub quota_capacity: Option<Capacity>,
    #[serde(default)]
    pub quota_details: serde_json::Value,
    #[serde(default)]
    pub recent_requests: Vec<Bucket>,
    #[serde(default)]
    pub cooldowns: Option<Vec<Cooldown>>,
}

impl Credential {
    pub fn display_name(&self) -> Option<&str> {
        self.account_name
            .as_deref()
            .and_then(crate::fmt::public_label)
    }

    pub fn provider_id(&self) -> String {
        let raw = self
            .provider
            .as_deref()
            .or(self.kind.as_deref())
            .and_then(crate::fmt::public_label)
            .unwrap_or("unknown");
        match raw.to_lowercase().replace('_', "-").as_str() {
            "x-ai" | "grok" => "xai".into(),
            other => other.into(),
        }
    }

    pub fn cooling_down(&self) -> bool {
        self.cooldowns
            .iter()
            .flatten()
            .any(|c| c.remaining_seconds.unwrap_or(0.0) > 0.0)
    }

    pub fn has_problem(&self) -> bool {
        self.unavailable || matches!(self.status.as_str(), "error" | "unavailable" | "invalid")
    }
}

#[derive(Deserialize)]
struct Credentials {
    files: Vec<Credential>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct InFlight {
    #[serde(default)]
    pub in_flight: i64,
}

/// Everything one refresh brings back.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub today: UsageReport,
    pub week: UsageReport,
    pub keys: Vec<ClientKey>,
    pub credentials: Vec<Credential>,
    pub in_flight: i64,
    pub version: Option<String>,
    /// Unix seconds when this snapshot arrived.
    pub at: i64,
}

#[derive(Debug)]
pub enum Error {
    /// 401: the management key is wrong. Retrying would count toward the server's IP ban.
    Unauthorized,
    /// 403: the server banned this IP after failed logins.
    Banned,
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("The management key was rejected"),
            Self::Banned => f.write_str("Too many failed logins, try again in 30 minutes"),
            Self::Other(msg) => f.write_str(msg),
        }
    }
}

pub struct Client {
    agent: ureq::Agent,
    base: String,
    key: String,
}

impl Client {
    pub fn new(server: &str, key: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            base: normalize_server(server),
            key: key.to_string(),
        }
    }

    fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<(T, Option<String>), Error> {
        let url = format!("{}{PREFIX}{path}", self.base);
        let resp = self
            .agent
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.key))
            .call()
            .map_err(|e| Error::Other(format!("Can't reach the server ({e})")))?;
        Self::decode(path, resp)
    }

    pub fn refresh_quota(
        &self,
        index: &str,
        provider: &crate::quota::Provider,
    ) -> Result<Capacity, Error> {
        #[derive(Deserialize)]
        struct RelayResponse {
            status_code: u16,
            body: String,
        }
        let path = "/requests/api-call";
        let resp = self
            .agent
            .post(format!("{}{PREFIX}{path}", self.base))
            .header("Authorization", format!("Bearer {}", self.key))
            .send_json(provider.request(index))
            .map_err(|e| Error::Other(format!("Can't reach the server ({e})")))?;
        let (reply, _) = Self::decode::<RelayResponse>(path, resp)?;
        provider.capacity(reply.status_code, &reply.body)
    }

    fn decode<T: serde::de::DeserializeOwned>(
        path: &str,
        mut resp: ureq::http::Response<ureq::Body>,
    ) -> Result<(T, Option<String>), Error> {
        match resp.status().as_u16() {
            200..=299 => {}
            401 => return Err(Error::Unauthorized),
            403 => return Err(Error::Banned),
            code => {
                return Err(Error::Other(format!(
                    "The server answered {code} for {path}"
                )));
            }
        }
        let version = resp
            .headers()
            .get("x-cpa-version")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_json::<T>()
            .map_err(|e| Error::Other(format!("Unexpected reply from {path} ({e})")))?;
        Ok((body, version))
    }

    pub fn snapshot(&self, today: &str, week_start: &str) -> Result<Snapshot, Error> {
        // Credentials first: it fails fast on a bad key, before the heavier usage reports.
        let (creds, version) = self.get::<Credentials>("/credentials")?;
        let (today_report, _) =
            self.get::<UsageReport>(&format!("/usage-costs?from={today}&to={today}"))?;
        let (week, _) =
            self.get::<UsageReport>(&format!("/usage-costs?from={week_start}&to={today}"))?;
        let (keys, _) = self.get::<ClientKeys>("/client-api-keys")?;
        let in_flight = self
            .get::<InFlight>("/observability/requests/in-flight")
            .map(|(v, _)| v.in_flight)
            .unwrap_or(0);
        Ok(Snapshot {
            today: today_report,
            week,
            keys: keys.keys,
            credentials: creds.files,
            in_flight,
            version,
            at: crate::fmt::now_unix(),
        })
    }

    /// The raw client keys, paired with the ids `/client-api-keys` reports for them.
    pub fn raw_keys(&self) -> Result<Vec<(String, String)>, Error> {
        let (keys, _) = self.get::<Vec<String>>("/config/access/api-keys")?;
        Ok(keys.into_iter().map(|k| (key_id(&k), k)).collect())
    }
}

/// The server's id for a client key: the first 8 bytes of its SHA-256, in hex.
pub fn key_id(key: &str) -> String {
    Sha256::digest(key.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Accepts what people paste: a bare host, the dashboard URL, or one ending in `/api`.
pub fn normalize_server(input: &str) -> String {
    let mut s = input.trim().trim_end_matches('/').to_string();
    if !s.contains("://") {
        s = format!("https://{s}");
    }
    for suffix in [PREFIX, "/api"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.to_string();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ids_match_the_server() {
        // sha256("abc") = ba7816bf8f01cfea…
        assert_eq!(key_id("abc"), "ba7816bf8f01cfea");
    }

    #[test]
    fn server_urls_normalize_to_the_origin() {
        for input in [
            "lame-proxy.ordinity.com",
            "https://lame-proxy.ordinity.com/",
            "https://lame-proxy.ordinity.com/api",
            "https://lame-proxy.ordinity.com/api/v8/management",
        ] {
            assert_eq!(
                normalize_server(input),
                "https://lame-proxy.ordinity.com",
                "{input}"
            );
        }
        assert_eq!(normalize_server("http://dell:8954"), "http://dell:8954");
    }

    #[test]
    fn credential_identity_uses_only_a_safe_display_name() {
        let mut c: Credential = serde_json::from_str(
            r#"{
            "name":"codex-person@example.com.json", "email":"person@example.com",
            "project_id":"private-project", "account":"secret", "type":"codex"
        }"#,
        )
        .unwrap();
        assert_eq!(c.provider_id(), "codex");
        assert_eq!(c.display_name(), None);
        for name in [
            " ",
            "person@example.com",
            "Work <person@example.com>",
            "person%40example.com",
            "person＠example.com",
        ] {
            c.account_name = Some(name.into());
            assert_eq!(c.display_name(), None);
        }
        c.account_name = Some("  Venn  ".into());
        assert_eq!(c.display_name(), Some("Venn"));
    }
}
