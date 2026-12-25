//! Number, money and time formatting shared by the panel and the menu bar title.

use chrono::{DateTime, Duration, Utc};

/// Hide the whole label, including the local part of an embedded address.
pub fn public_label(raw: &str) -> Option<&str> {
    let label = raw.trim();
    if label.is_empty() || label.contains(['@', '＠', '﹫']) || label.contains("%40") {
        None
    } else {
        Some(label)
    }
}

pub fn now_unix() -> i64 {
    Utc::now().timestamp()
}

/// The usage API's day boundaries are UTC, like the web app's presets.
pub fn utc_day(offset_days: i64) -> String {
    (Utc::now() + Duration::days(offset_days))
        .format("%Y-%m-%d")
        .to_string()
}

pub fn usd(v: f64) -> String {
    if v >= 10_000.0 {
        format!("${:.1}k", v / 1000.0)
    } else if v >= 100.0 {
        format!("${}", group(v.round() as i64))
    } else {
        format!("${v:.2}")
    }
}

/// Short enough for the menu bar: `$2.3k`, `$412`, `$8.40`.
pub fn usd_short(v: f64) -> String {
    if v >= 1000.0 {
        format!("${:.1}k", v / 1000.0)
    } else if v >= 100.0 {
        format!("${:.0}", v)
    } else {
        format!("${v:.2}")
    }
}

pub fn count(n: i64) -> String {
    let f = n as f64;
    if n >= 1_000_000_000 {
        format!("{:.2}B", f / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.1}M", f / 1e6)
    } else if n >= 10_000 {
        format!("{:.1}k", f / 1e3)
    } else {
        group(n)
    }
}

fn group(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn parse_time(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp())
}

/// `in 3d 4h`, `in 2h 10m`, `in 5m`, `now`.
pub fn until(target: i64, now: i64) -> String {
    let secs = target - now;
    if secs <= 30 {
        return "now".into();
    }
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("in {d}d {h}h")
    } else if h > 0 {
        format!("in {h}h {m}m")
    } else {
        format!("in {}m", m.max(1))
    }
}

/// `just now`, `40s ago`, `3m ago`.
pub fn ago(then: i64, now: i64) -> String {
    let secs = (now - then).max(0);
    if secs < 10 {
        "just now".into()
    } else if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h ago", secs / 3600)
    }
}

/// `Mon`, `Tue`… for a `YYYY-MM-DD` day.
pub fn weekday(date: &str) -> String {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%a").to_string())
        .unwrap_or_default()
}

/// The server version for the footer: "v6.9.41" for releases, as-is for local builds ("dev").
pub fn version(raw: &str) -> String {
    let v = raw.trim_start_matches('v');
    if v.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{v}")
    } else {
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version("6.9.41"), "v6.9.41");
        assert_eq!(version("v6.9.41"), "v6.9.41");
        assert_eq!(version("dev"), "dev");
    }

    #[test]
    fn money_stays_short() {
        assert_eq!(usd(8.4), "$8.40");
        assert_eq!(usd(2270.14), "$2,270");
        assert_eq!(usd(12_345.0), "$12.3k");
        assert_eq!(usd_short(2270.14), "$2.3k");
        assert_eq!(usd_short(412.2), "$412");
        assert_eq!(usd_short(0.0), "$0.00");
    }

    #[test]
    fn counts_group_then_abbreviate() {
        assert_eq!(count(9_733), "9,733");
        assert_eq!(count(12_948), "12.9k");
        assert_eq!(count(2_125_793_132), "2.13B");
    }

    #[test]
    fn relative_times() {
        assert_eq!(until(100 + 3 * 86_400 + 4 * 3600, 100), "in 3d 4h");
        assert_eq!(until(100 + 2 * 3600 + 600, 100), "in 2h 10m");
        assert_eq!(until(100, 100), "now");
        assert_eq!(ago(0, 200), "3m ago");
        assert_eq!(parse_time("2027-01-01T02:00:00Z"), Some(1_798_768_800));
        assert_eq!(weekday("2026-12-25"), "Fri");
    }
}
