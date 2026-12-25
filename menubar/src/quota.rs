//! Single-account usage checks through the Management Center's API relay.
//! The proxy substitutes the provider token. The Mac only needs the account index.
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::api::{Capacity, Credential, Error, Window};

pub enum Provider {
    Claude,
    Codex(Option<String>),
}

impl Capacity {
    pub fn timestamp(&self) -> Option<i64> {
        self.fetched_at.as_deref().and_then(crate::fmt::parse_time)
    }

    // The dashboard saves richer cards separately from the background poll.
    // Read their successful windows without overwriting plan or billing details.
    fn from_dashboard(details: &Value, provider: &str) -> Option<Self> {
        let data = &details["data"];
        let state = &data["state"];
        if data["version"] != 1 || data["type"] != provider || state["status"] != "success" {
            return None;
        }
        let windows: Vec<_> = state["windows"]
            .as_array()?
            .iter()
            .filter_map(|row| {
                let reset = row["resetAtMs"]
                    .as_i64()
                    .and_then(DateTime::from_timestamp_millis)
                    .map(|d| d.to_rfc3339());
                Some(window(
                    row["id"].as_str()?,
                    row["label"].as_str()?,
                    number(&row["usedPercent"])?,
                    reset,
                ))
            })
            .collect();
        let fetched_at = details["saved_at"].as_str()?.to_owned();
        (!windows.is_empty()).then_some(Self {
            windows,
            fetched_at: Some(fetched_at),
            last_error: None,
        })
    }
}

impl Credential {
    pub fn use_latest_quota(&mut self, previous: Option<&Credential>) {
        let details = self.quota_details.take();
        if self.quota_provider().is_none() {
            return;
        }
        let saved = Capacity::from_dashboard(&details, &self.provider_id());
        let previous = previous.and_then(|c| c.quota_capacity.as_ref());
        // A manual relay request does not advance the server's background poll.
        for candidate in [saved.as_ref(), previous].into_iter().flatten() {
            if candidate.timestamp() > self.quota_capacity.as_ref().and_then(Capacity::timestamp) {
                self.quota_capacity = Some(candidate.clone());
            }
        }
    }

    pub fn quota_provider(&self) -> Option<Provider> {
        if self.disabled || self.auth_index.is_empty() {
            return None;
        }
        match self.provider_id().as_str() {
            "claude" => Some(Provider::Claude),
            "codex" => Some(Provider::Codex(
                self.id_token
                    .as_ref()
                    .and_then(|claims| claims.chatgpt_account_id.clone()),
            )),
            _ => None,
        }
    }
}

impl Provider {
    // Keep the targets and headers aligned with management-center/src/utils/quota/constants.ts.
    pub fn request(&self, index: &str) -> Value {
        let (url, mut header) = match self {
            Self::Claude => (
                "https://api.anthropic.com/api/oauth/usage",
                json!({
                    "User-Agent":"claude-cli/2.1.280 (external, cli)",
                    "anthropic-beta":"oauth-2025-04-20",
                    "Accept":"application/json"
                }),
            ),
            Self::Codex(account) => {
                let mut header = json!({
                    "User-Agent":"codex-tui/0.149.1 (Mac OS 26.5.2; arm64) iTerm.app/3.6.11 (codex-tui; 0.149.1)"
                });
                if let Some(id) = account {
                    header["Chatgpt-Account-Id"] = json!(id);
                }
                ("https://chatgpt.com/backend-api/wham/usage", header)
            }
        };
        header["Authorization"] = json!("Bearer $TOKEN$");
        header["Content-Type"] = json!("application/json");
        json!({"authIndex":index, "method":"GET", "url":url, "header":header})
    }

    pub fn capacity(&self, status: u16, body: &str) -> Result<Capacity, Error> {
        // A provider 401 applies to this card only. Only a management 401 stops polling.
        if !(200..300).contains(&status) {
            return Err(Error::Other(format!("Quota check returned {status}")));
        }
        let payload: Value = serde_json::from_str(body)
            .map_err(|_| Error::Other("Invalid quota response".into()))?;
        let now = Utc::now();
        let windows = match self {
            Self::Claude => claude(&payload),
            Self::Codex(_) => codex(&payload, now.timestamp()),
        };
        if windows.is_empty() {
            return Err(Error::Other("No quota data returned".into()));
        }
        Ok(Capacity {
            windows,
            fetched_at: Some(now.to_rfc3339()),
            last_error: None,
        })
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}

fn window(id: &str, label: &str, used: f64, reset_at: Option<String>) -> Window {
    Window {
        id: id.into(),
        label: label.into(),
        known: true,
        remaining_percent: (100.0 - used).clamp(0.0, 100.0),
        reset_at,
    }
}

fn claude(payload: &Value) -> Vec<Window> {
    let mut windows = Vec::new();
    for (key, label) in [
        ("five_hour", "5-hour limit"),
        ("seven_day", "7-day limit"),
        ("seven_day_oauth_apps", "7-day OAuth apps"),
        ("seven_day_opus", "7-day Opus"),
        ("seven_day_sonnet", "7-day Sonnet"),
        ("seven_day_cowork", "7-day Cowork"),
    ] {
        let row = &payload[key];
        if let Some(used) = number(&row["utilization"]) {
            windows.push(window(
                &key.replace('_', "-"),
                label,
                used,
                row["resets_at"].as_str().map(str::to_owned),
            ));
        }
    }

    // The scoped row replaces the old Fable meter. The old field may now be a dollar pool.
    let fable = payload["limits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            v["kind"] == "weekly_scoped"
                && number(&v["percent"]).is_some()
                && v["scope"]["model"]["display_name"]
                    .as_str()
                    .is_some_and(|name| {
                        matches!(name.to_ascii_lowercase().as_str(), "fable" | "fable 5")
                    })
        })
        .max_by_key(|v| v["is_active"] == true);
    let legacy = &payload["iguana_necktie"];
    let (row, used) = if let Some(limit) = fable {
        (limit, number(&limit["percent"]))
    } else if ["limit_dollars", "used_dollars", "remaining_dollars"]
        .iter()
        .all(|key| number(&legacy[key]).is_none())
    {
        (legacy, number(&legacy["utilization"]))
    } else {
        return windows;
    };
    if let Some(used) = used {
        windows.push(window(
            "seven-day-fable",
            "7-day Fable 5",
            used,
            row["resets_at"].as_str().map(str::to_owned),
        ));
    }
    windows
}

fn codex(payload: &Value, now: i64) -> Vec<Window> {
    let mut windows = Vec::new();
    let mut append = |limit: &Value, prefix: &str, name: &str| {
        for (key, primary) in [("primary_window", true), ("secondary_window", false)] {
            let row = &limit[key];
            // Weekly-only plans also put their only limit in primary_window.
            let (period, label) = match row["limit_window_seconds"].as_i64() {
                Some(2_419_200..=2_678_400) => ("monthly", "Monthly limit"),
                Some(604800) => ("weekly", "Weekly limit"),
                Some(18000) => ("five-hour", "5-hour limit"),
                _ if primary => ("five-hour", "5-hour limit"),
                _ => ("weekly", "Weekly limit"),
            };
            let reset = row["reset_at"]
                .as_i64()
                .or_else(|| now.checked_add(row["reset_after_seconds"].as_i64()?))
                .and_then(|t| DateTime::from_timestamp(t, 0))
                .map(|t| t.to_rfc3339());
            let used = number(&row["used_percent"]).or_else(|| {
                (reset.is_some() && (limit["limit_reached"] == true || limit["allowed"] == false))
                    .then_some(100.0)
            });
            if let Some(used) = used {
                let title = if name.is_empty() {
                    label.to_owned()
                } else {
                    format!("{name} {}", label.to_lowercase())
                };
                windows.push(window(&format!("{prefix}{period}"), &title, used, reset));
            }
        }
    };
    append(&payload["rate_limit"], "", "");
    append(
        &payload["code_review_rate_limit"],
        "code-review-",
        "Code review",
    );
    if let Some(extra) = payload["additional_rate_limits"].as_array() {
        for (i, item) in extra.iter().enumerate() {
            let name = item["limit_name"]
                .as_str()
                .or_else(|| item["metered_feature"].as_str())
                .unwrap_or("Additional");
            append(&item["rate_limit"], &format!("extra-{i}-"), name);
        }
    }
    windows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_polls_cannot_undo_a_manual_reading() {
        let mut previous = crate::fixtures::snapshot().credentials.remove(0);
        let mut next = previous.clone();
        previous.quota_capacity.as_mut().unwrap().fetched_at = Some("2026-12-25T10:15:00Z".into());
        next.quota_capacity.as_mut().unwrap().fetched_at = Some("2026-12-25T10:10:00Z".into());
        next.use_latest_quota(Some(&previous));
        assert_eq!(
            next.quota_capacity.as_ref().unwrap().fetched_at.as_deref(),
            Some("2026-12-25T10:15:00Z")
        );
        next.quota_details = json!({"saved_at":"2026-12-25T10:16:00Z","data":{"version":1,"type":"claude",
            "state":{"status":"success","windows":[{"id":"seven-day","label":"7-day limit","usedPercent":88}]}}});
        next.use_latest_quota(Some(&previous));
        assert_eq!(
            next.quota_capacity.unwrap().windows[0].remaining_percent,
            12.0
        );
    }

    #[test]
    fn scoped_claude_limit_replaces_legacy_fable_and_allows_no_session() {
        let result = Provider::Claude.capacity(200,r#"{
            "five_hour":null, "seven_day":{"utilization":35},
            "iguana_necktie":{"utilization":20},
            "limits":[{"kind":"weekly_scoped","scope":{"model":{"display_name":"Fable 5"}},"percent":81}]
        }"#).unwrap();
        assert_eq!(result.windows.len(), 2);
        assert_eq!(result.windows[1].id, "seven-day-fable");
        assert_eq!(result.windows[1].remaining_percent, 19.0);
    }

    #[test]
    fn codex_weekly_only_plan_has_no_five_hour_row() {
        let provider = Provider::Codex(Some("team-id".into()));
        let req = provider.request("one");
        assert_eq!(req["authIndex"], "one");
        assert_eq!(req["header"]["Chatgpt-Account-Id"], "team-id");
        let result = provider.capacity(200, r#"{"rate_limit":{"primary_window":{"limit_window_seconds":604800,"used_percent":97,"reset_at":1800000000}}}"#).unwrap();
        assert_eq!(result.windows[0].id, "weekly");
        assert_eq!(result.windows[0].remaining_percent, 3.0);
        assert!(result.windows[0].reset_at.is_some());
        assert!(matches!(provider.capacity(401, ""), Err(Error::Other(_))));
        assert!(provider.capacity(200, "{}").is_err());
    }
}
