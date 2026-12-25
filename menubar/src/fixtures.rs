//! Named states for `--snap` and `--scene`, built from made-up data so they render without a
//! server.

use std::sync::Arc;

use crate::api::{ClientKey, Credential, Snapshot, UsageReport};
use crate::{Conn, State, Tab};

/// 2026-12-25T15:00:00Z.
const AT: i64 = 1_798_210_800;

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("usage", |s| live(s, Tab::Usage)),
    ("quotas", |s| live(s, Tab::Quotas)),
    ("quota-checks", |s| {
        live(s, Tab::Quotas);
        s.quota_checks
            .insert("sample0".into(), crate::QuotaCheck::Checking);
        s.quota_checks
            .insert("sample1".into(), crate::QuotaCheck::Updated(s.now));
        s.quota_checks
            .insert("sample2".into(), crate::QuotaCheck::Failed(s.now));
    }),
    ("keys", |s| live(s, Tab::Keys)),
    ("keys-revealed", |s| {
        live(s, Tab::Keys);
        s.revealed = Some("a1b2c3d4e5f60718".into());
        s.raw_keys.insert(
            "a1b2c3d4e5f60718".into(),
            "sk-vibe-7Hq2mX9pLr4tWc8nZb3e".into(),
        );
        s.copied = Some("a1b2c3d4e5f60718".into());
    }),
    ("settings", |s| {
        live(s, Tab::Usage);
        s.settings_open = true;
        s.key = rune::TextEdit::new("not-a-real-management-key");
    }),
    ("rejected", |s| {
        s.key = rune::TextEdit::new("wrong-key");
        s.conn = Conn::Rejected("The management key was rejected".into());
        s.settings_open = true;
    }),
    ("loading", |s| {
        s.conn = Conn::Loading;
        s.settings_open = false;
    }),
];

fn live(s: &mut State, tab: Tab) {
    s.snap = Some(Arc::new(snapshot()));
    s.conn = Conn::Live;
    s.now = AT + 12;
    s.tab = tab;
    s.settings_open = false;
}

pub fn snapshot() -> Snapshot {
    let today: UsageReport = parse(TODAY);
    let week: UsageReport = parse(WEEK);
    let keys: Vec<ClientKey> = parse(KEYS);
    let credentials: Vec<Credential> = parse(CREDENTIALS);
    Snapshot {
        today,
        week,
        keys,
        credentials,
        in_flight: 6,
        version: Some("6.9.41".into()),
        at: AT,
    }
}

fn parse<T: serde::de::DeserializeOwned>(json: &str) -> T {
    serde_json::from_str(json).expect("fixture matches the api types")
}

const TODAY: &str = r#"{
  "totals": {"requests": 12948, "successful": 12812, "failed": 136, "total_tokens": 2131000000, "estimated_usd": 2270.42},
  "by_provider_model": [
    {"key": "claude/claude-opus-4-5", "requests": 6120, "total_tokens": 1210000000, "estimated_usd": 1534.10},
    {"key": "codex/gpt-5.2-codex", "requests": 4210, "total_tokens": 640000000, "estimated_usd": 512.80},
    {"key": "claude/claude-sonnet-4-5", "requests": 1980, "total_tokens": 221000000, "estimated_usd": 198.32},
    {"key": "codex/gpt-5-mini", "requests": 590, "total_tokens": 54000000, "estimated_usd": 22.70},
    {"key": "claude/claude-haiku-4-5", "requests": 48, "total_tokens": 6000000, "estimated_usd": 2.50}
  ]
}"#;

const WEEK: &str = r#"{
  "totals": {"requests": 71230, "successful": 70100, "failed": 1130, "total_tokens": 11800000000, "estimated_usd": 11942.18},
  "daily": [
    {"date": "2026-12-19", "estimated_usd": 1410.20, "requests": 8800},
    {"date": "2026-12-20", "estimated_usd": 980.55, "requests": 6100},
    {"date": "2026-12-21", "estimated_usd": 1702.90, "requests": 10120},
    {"date": "2026-12-22", "estimated_usd": 2104.33, "requests": 11870},
    {"date": "2026-12-23", "estimated_usd": 1888.01, "requests": 10900},
    {"date": "2026-12-24", "estimated_usd": 1585.77, "requests": 10492},
    {"date": "2026-12-25", "estimated_usd": 2270.42, "requests": 12948}
  ]
}"#;

const KEYS: &str = r#"[
  {"id": "a1b2c3d4e5f60718", "name": "master", "masked_key": "sk-v...Zb3e", "today_usd": 1630.12, "today_requests": 9120, "today_tokens": 1540000000},
  {"id": "b2c3d4e5f6071829", "name": "Raghav", "masked_key": "sk-v...41aa", "daily_limit_usd": 100, "today_usd": 86.40, "today_requests": 702, "today_tokens": 81000000},
  {"id": "c3d4e5f60718293a", "name": "diyadiya", "masked_key": "sk-v...9f0c", "today_usd": 553.90, "today_requests": 3101, "today_tokens": 505000000},
  {"id": "d4e5f60718293a4b", "name": "sandbox key", "masked_key": "sk-v...c77d", "disabled": true, "daily_limit_usd": 5, "today_usd": 0, "today_requests": 25, "today_tokens": 5000000}
]"#;

const CREDENTIALS: &str = r#"[
  {"auth_index": "sample0", "name": "claude-venn.json", "type": "claude", "account_name": "Venn", "email": "venn@example.com", "status": "active",
   "quota_capacity": {"windows": [
     {"id": "five_hour", "label": "5-hour", "remaining_percent": 62, "known": true, "reset_at": "2026-12-25T17:10:00Z"},
     {"id": "seven_day", "label": "Weekly", "remaining_percent": 24, "known": true, "reset_at": "2026-12-28T19:00:00Z"}
   ]},
   "recent_requests": [{"success":180,"failed":1},{"success":210,"failed":0},{"success":240,"failed":3},{"success":198,"failed":0},{"success":260,"failed":2},{"success":301,"failed":0},{"success":288,"failed":4},{"success":250,"failed":0},{"success":230,"failed":1},{"success":270,"failed":0},{"success":310,"failed":2},{"success":330,"failed":0},{"success":295,"failed":0},{"success":280,"failed":6},{"success":340,"failed":0},{"success":360,"failed":1},{"success":320,"failed":0},{"success":350,"failed":2},{"success":390,"failed":0},{"success":372,"failed":3}]},
  {"auth_index": "sample1", "name": "claude-pulsar.json", "type": "claude", "account_name": "Pulsar", "email": "pulsar@example.com", "status": "active",
   "cooldowns": [{"remaining_seconds": 840}],
   "quota_capacity": {"windows": [
     {"id": "five_hour", "label": "5-hour", "remaining_percent": 7, "known": true, "reset_at": "2026-12-25T15:52:00Z"},
     {"id": "seven_day", "label": "Weekly", "remaining_percent": 41, "known": true, "reset_at": "2026-12-29T08:00:00Z"}
   ]},
   "recent_requests": [{"success":90,"failed":0},{"success":120,"failed":2},{"success":110,"failed":0},{"success":140,"failed":1},{"success":150,"failed":0},{"success":130,"failed":9},{"success":60,"failed":14},{"success":20,"failed":8},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0},{"success":0,"failed":0}]},
  {"auth_index": "sample2", "name": "codex-work@example.com.json", "type": "codex", "email": "work@example.com", "status": "active",
   "quota_capacity": {"windows": [
     {"id": "primary", "label": "5-hour", "remaining_percent": 88, "known": true, "reset_at": "2026-12-25T19:30:00Z"},
     {"id": "secondary", "label": "Weekly", "remaining_percent": 53, "known": true, "reset_at": "2026-12-30T00:00:00Z"}
   ]},
   "recent_requests": [{"success":60,"failed":0},{"success":70,"failed":0},{"success":66,"failed":1},{"success":72,"failed":0},{"success":80,"failed":0},{"success":75,"failed":0},{"success":90,"failed":0},{"success":84,"failed":2},{"success":95,"failed":0},{"success":101,"failed":0},{"success":98,"failed":0},{"success":110,"failed":1},{"success":120,"failed":0},{"success":118,"failed":0},{"success":130,"failed":0},{"success":125,"failed":0},{"success":140,"failed":3},{"success":138,"failed":0},{"success":150,"failed":0},{"success":146,"failed":0}]},
  {"auth_index": "sample3", "name": "codex-spare.json", "type": "codex", "account_name": "spare@example.com", "email": "spare@example.com", "status": "active", "disabled": true,
   "quota_capacity": {"windows": [], "last_error": "Quota unavailable for spare@example.com"},
   "recent_requests": []}
]"#;
