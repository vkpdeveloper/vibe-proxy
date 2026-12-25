//! The panel: a header, three tabs (quotas, usage, API keys), settings, and a status footer.
//!
//! Styling follows the Management Center: black surfaces, 1px borders, one bordered box per
//! list, 4px meters, violet only for the selected thing.

use rune::{
    Color, Cx, Edge, El, Icon, ScrollSpec, Spring, TextStyle, Transition, Tx, Vec2, col, el, icon,
    row, spacer, text, text_input,
};
use rune_kit::{Kit, RollingText};

use crate::api::{ClientKey, Credential, Snapshot, Totals, Window};
use crate::theme::{self, P, mono, num, sans};
use crate::{Conn, QuotaCheck, State, Tab, fmt, icons, providers};

const PAD: f32 = 14.0;
/// Seconds between successive items' entrances when a tab opens.
const STAGGER: f32 = 0.035;

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let body = if s.settings_open {
        settings(s)
    } else {
        tab_body(s)
    };
    col()
        .w_full()
        .h_full()
        .fill(P.bg)
        .border(1.0, P.border)
        .radius(14.0)
        .clip_rounded(14.0)
        .child(header(s))
        .child(body)
        .child(divider())
        .child(footer(s))
}

// ---------------------------------------------------------------- chrome

fn header(s: &State) -> El {
    let logo = el()
        .size(22.0, 22.0)
        .radius(6.5)
        .fill(Color::WHITE)
        .center()
        .child(icon(&icons::MARK, 16.0).color(Color::BLACK));
    let mut bar = row().key("header").h(50.0).px(PAD).gap(9.0).center_y();
    if s.settings_open && !matches!(s.conn, Conn::NoKey) {
        bar = bar.child(icon_button(
            "back",
            &icons::ARROW_LEFT01,
            "Back",
            |s: &mut State, _| s.settings_open = false,
            0,
        ));
    }
    bar = bar
        .child(logo)
        .child(text("Vibe Proxy").font(sans(14.0, 620.0)).color(P.text))
        .child(status_dot(&s.conn))
        .child(spacer());
    if !s.settings_open {
        bar = bar
            .child(icon_button(
                "refresh",
                &icons::REFRESH01,
                "Refresh",
                |s: &mut State, _| s.refresh(),
                s.spins,
            ))
            .child(icon_button(
                "dashboard",
                &icons::LINK_SQUARE02,
                "Open dashboard",
                |s: &mut State, tx| s.open_dashboard(tx),
                0,
            ));
    }
    bar.child(icon_button(
        "settings",
        &icons::SETTINGS01,
        "Settings",
        |s: &mut State, _| {
            if matches!(s.conn, Conn::NoKey) {
                return;
            }
            s.settings_open = !s.settings_open;
        },
        0,
    ))
}

fn status_dot(conn: &Conn) -> El {
    let (color, help) = match conn {
        Conn::Live => (P.success, "Live"),
        Conn::Loading | Conn::NoKey => (P.faint, "Connecting"),
        Conn::Failed(_) => (P.warning, "Can't reach the server"),
        Conn::Rejected(_) => (P.danger, "Key rejected"),
    };
    el().key("status-dot")
        .size(7.0, 7.0)
        .radius(3.5)
        .fill(color)
        .motion(theme::GLIDE)
        .help(help)
        .label(help)
}

fn icon_button(
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    on: fn(&mut State, &mut Tx),
    turns: u32,
) -> El {
    el().key(key)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .hover(P.secondary)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .child(
            icon(glyph, 16.0)
                .key(format!("{key}-glyph"))
                .color(P.text_muted)
                .rotate(turns as f32 * std::f32::consts::TAU)
                .rotate_motion(theme::TURN),
        )
        .on_press(on)
}

fn tabs(s: &State) -> El {
    let mut pills = row()
        .key("tab-pills")
        .absolute(3.0, 3.0)
        .w(PANEL_INNER - 6.0)
        .h(28.0);
    let mut labels = row()
        .key("tab-labels")
        .absolute(3.0, 3.0)
        .w(PANEL_INNER - 6.0)
        .h(28.0);
    for tab in Tab::ALL {
        let on = s.tab == tab;
        let mut slot = el().key(format!("tab-slot-{tab:?}")).grow(1.0).h_full();
        if on {
            slot = slot.child(
                el().key(format!("tab-pill-{tab:?}"))
                    .matched("tab-pill")
                    .matched_in_place()
                    .w_full()
                    .h_full()
                    .radius(7.0)
                    .fill(P.input)
                    .border(1.0, Color::WHITE.alpha(0.06)),
            );
        }
        pills = pills.child(slot);
        labels = labels.child(
            el().key(format!("tab-{tab:?}"))
                .grow(1.0)
                .h_full()
                .center()
                .role("tab")
                .label(tab.label())
                .checked(on)
                .focusable(true)
                .child(
                    text(tab.label())
                        .font(sans(12.5, if on { 600.0 } else { 520.0 }))
                        .color(if on { P.text } else { P.text_muted })
                        .motion(theme::GLIDE),
                )
                .on_press(move |s: &mut State| s.select_tab(tab)),
        );
    }
    el().key("tabs")
        .mx(PAD)
        .h(34.0)
        .radius(10.0)
        .fill(P.muted)
        .border(1.0, P.border)
        .child(pills)
        .child(labels)
}

const PANEL_INNER: f32 = crate::PANEL.0 - PAD * 2.0;

fn footer(s: &State) -> El {
    let status = match (&s.conn, &s.snap) {
        (Conn::Live, Some(snap)) => format!("Updated {}", fmt::ago(snap.at, s.now)),
        (Conn::Failed(_), Some(snap)) => {
            format!("Offline, last update {}", fmt::ago(snap.at, s.now))
        }
        (Conn::Failed(_), None) => "Can't reach the server".into(),
        (Conn::Rejected(_), _) => "Key rejected".into(),
        (Conn::NoKey, _) => "Not connected".into(),
        _ => "Connecting".into(),
    };
    let version = s
        .snap
        .as_ref()
        .and_then(|snap| snap.version.clone())
        .map(|v| fmt::version(&v));
    let mut bar = row()
        .key("footer")
        .h(34.0)
        .px(PAD)
        .gap(8.0)
        .center_y()
        .child(
            text(status)
                .font(sans(11.5, 480.0))
                .color(P.faint)
                .truncate(),
        )
        .child(spacer());
    if let Some(v) = version {
        bar = bar.child(text(v).font(mono(11.0)).color(P.faint));
    }
    bar
}

// ---------------------------------------------------------------- tabs

fn tab_body(s: &State) -> El {
    let Some(snap) = s.snap.as_deref() else {
        return col().grow(1.0).min_h(0.0).child(tabs(s)).child(empty(s));
    };
    let items = match s.tab {
        Tab::Usage => usage(snap),
        Tab::Quotas => quotas(s, snap),
        Tab::Keys => keys(s, snap),
    };
    // Content slides in from the side the pill moved toward; the old tab fades out in place.
    let dx = if s.tab.index() >= s.prev_tab.index() {
        14.0
    } else {
        -14.0
    };
    let mut list = col()
        .key(format!("content-{:?}-{}", s.tab, s.opens))
        .w_full()
        .px(PAD)
        .pt(12.0)
        .pb(PAD)
        .gap(10.0)
        .transition(Transition::asymmetric(
            Transition::offset(dx, 0.0).combined(Transition::opacity()),
            Transition::opacity(),
        ));
    for (i, item) in items.into_iter().enumerate() {
        list = list.child(
            item.transition(Transition::offset(0.0, 8.0).combined(Transition::opacity()))
                .enter_delay(i as f32 * STAGGER),
        );
    }
    col().grow(1.0).min_h(0.0).child(tabs(s)).child(
        col()
            .key(format!("scroll-{:?}", s.tab))
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(12.0)
            .child(list),
    )
}

fn empty(s: &State) -> El {
    let (title, detail) = match &s.conn {
        Conn::Failed(msg) => ("Can't reach the server", Some(msg.clone())),
        Conn::Rejected(msg) => ("Key rejected", Some(msg.clone())),
        _ => ("Loading", None),
    };
    let mut c = col()
        .key("empty")
        .grow(1.0)
        .center()
        .gap(6.0)
        .px(28.0)
        .child(text(title).font(sans(13.5, 600.0)).color(P.text));
    if let Some(detail) = detail {
        c = c.child(
            text(
                fmt::public_label(&detail)
                    .unwrap_or("Connection failed")
                    .to_owned(),
            )
            .font(sans(12.0, 450.0))
            .color(P.text_muted)
            .wrap()
            .align(rune::Align::Center),
        );
    }
    if matches!(s.conn, Conn::Failed(_)) {
        c = c
            .child(el().h(6.0))
            .child(button("retry", "Try again", false, |s: &mut State, _| {
                s.refresh()
            }));
    }
    c.transition(Transition::opacity())
}

/// The web app's surface for a group: one bordered, rounded box.
fn card(key: impl Into<String>) -> El {
    col()
        .key(key.into())
        .w_full()
        .fill(P.card)
        .border(1.0, P.border)
        .radius(12.0)
}

fn label(t: impl Into<String>) -> El {
    text(t.into()).font(sans(11.5, 520.0)).color(P.text_muted)
}

fn divider() -> El {
    el().w_full().h(1.0).fill(P.border)
}

fn rolling(key: &str, value: String, v: f64, font: TextStyle, color: Color, k: &Kit) -> El {
    RollingText::new(key.to_string(), value)
        .value(v)
        .font(font)
        .color(color)
        .spring(theme::DATA)
        .build(k)
}

// ---------------------------------------------------------------- usage

fn success_rate(t: &Totals) -> Option<f64> {
    (t.requests > 0).then(|| t.successful as f64 * 100.0 / t.requests as f64)
}

fn usage(snap: &Snapshot) -> Vec<El> {
    let k = Kit::neutral(true);
    let today = &snap.today.totals;

    let week_total: f64 = snap.week.totals.estimated_usd;
    let hero = card("hero")
        .padding(PAD)
        .gap(4.0)
        .child(
            row()
                .center_y()
                .child(label("Spend today"))
                .child(spacer())
                .child(in_flight(snap.in_flight, &k)),
        )
        .child(rolling(
            "spend-today",
            fmt::usd(today.estimated_usd),
            today.estimated_usd,
            num(32.0, 640.0).lh(40.0),
            P.text,
            &k,
        ))
        .child(
            row()
                .gap(4.0)
                .child(text("This week").font(sans(12.0, 460.0)).color(P.faint))
                .child(rolling(
                    "spend-week",
                    fmt::usd(week_total),
                    week_total,
                    num(12.0, 560.0),
                    P.text_muted,
                    &k,
                )),
        )
        .child(el().h(10.0))
        .child(traffic(snap));

    let rate = success_rate(today);
    let stat = |key: &str, name: &str, value: String, v: f64, color: Color| {
        col()
            .key(key.to_string())
            .grow(1.0)
            .w(0.0)
            .py(11.0)
            .px(12.0)
            .gap(3.0)
            .child(label(name))
            .child(rolling(
                &format!("{key}-v"),
                value,
                v,
                num(15.0, 600.0),
                color,
                &k,
            ))
    };
    let stats = row()
        .key("stats")
        .w_full()
        .fill(P.card)
        .border(1.0, P.border)
        .radius(12.0)
        .child(stat(
            "requests",
            "Requests",
            fmt::count(today.requests),
            today.requests as f64,
            P.text,
        ))
        .child(el().w(1.0).h_full().fill(P.border))
        .child(stat(
            "tokens",
            "Tokens",
            fmt::count(today.total_tokens),
            today.total_tokens as f64,
            P.text,
        ))
        .child(el().w(1.0).h_full().fill(P.border))
        .child(stat(
            "success",
            "Success",
            rate.map_or("-".into(), |r| format!("{r:.1}%")),
            rate.unwrap_or(0.0),
            rate.map_or(P.text, theme::rate_color),
        ));

    vec![hero, stats, week(snap), top_models(snap)]
}

fn in_flight(n: i64, k: &Kit) -> El {
    let color = if n > 0 { P.primary } else { P.faint };
    row()
        .key("in-flight")
        .gap(5.0)
        .center_y()
        .motion(theme::DATA)
        .width_leads()
        .help("Requests running right now")
        .child(el().size(6.0, 6.0).radius(3.0).fill(color))
        .child(rolling(
            "in-flight-n",
            n.to_string(),
            n as f64,
            num(11.5, 560.0),
            P.text_muted,
            k,
        ))
        .child(text("in flight").font(sans(11.5, 460.0)).color(P.faint))
}

/// Requests across every account in the last 200 minutes, from each credential's ten-minute
/// buckets: successes in violet, failures stacked on top in red.
fn traffic(snap: &Snapshot) -> El {
    const H: f32 = 34.0;
    let len = snap
        .credentials
        .iter()
        .map(|c| c.recent_requests.len())
        .max()
        .unwrap_or(0);
    let mut buckets = vec![(0i64, 0i64); len];
    for c in &snap.credentials {
        // Align every series on its newest bucket.
        let offset = len - c.recent_requests.len();
        for (i, b) in c.recent_requests.iter().enumerate() {
            buckets[offset + i].0 += b.success;
            buckets[offset + i].1 += b.failed;
        }
    }
    let max = buckets.iter().map(|(s, f)| s + f).max().unwrap_or(0).max(1) as f32;
    let mut bars = row().key("traffic").w_full().h(H).items_end().gap(3.0);
    for (i, (ok, failed)) in buckets.iter().enumerate() {
        let total = (ok + failed) as f32;
        let h = if total > 0.0 {
            (H * total / max).max(2.0)
        } else {
            2.0
        };
        let fail_h = if total > 0.0 {
            h * *failed as f32 / total
        } else {
            0.0
        };
        let fill = if total > 0.0 {
            P.primary.alpha(0.85)
        } else {
            P.accent
        };
        bars = bars.child(
            col()
                .key(format!("bucket-{i}"))
                .grow(1.0)
                .w(0.0)
                .h(h)
                .radius(2.0)
                .clip_rounded(2.0)
                .fill(fill)
                .motion(theme::DATA)
                .transition(Transition::scale_anchor(0.0, Vec2::new(0.5, 1.0)))
                .enter_delay(0.12 + i as f32 * 0.012)
                .child(el().w_full().h(fail_h).fill(P.danger).motion(theme::DATA)),
        );
    }
    col().gap(5.0).child(bars).child(
        row()
            .child(text("3h ago").font(sans(10.5, 460.0)).color(P.faint))
            .child(spacer())
            .child(text("now").font(sans(10.5, 460.0)).color(P.faint)),
    )
}

fn week(snap: &Snapshot) -> El {
    const H: f32 = 64.0;
    let days = &snap.week.daily;
    let max = days
        .iter()
        .map(|d| d.totals.estimated_usd)
        .fold(0.0, f64::max)
        .max(0.01);
    let last = days.len().saturating_sub(1);
    let mut bars = row()
        .key("week-bars")
        .w_full()
        .h(H + 16.0)
        .items_end()
        .gap(6.0);
    for (i, d) in days.iter().enumerate() {
        let today = i == last;
        let h = ((H as f64) * d.totals.estimated_usd / max).max(3.0) as f32;
        bars = bars.child(
            col()
                .key(format!("day-{}", d.date))
                .grow(1.0)
                .w(0.0)
                .gap(5.0)
                .center_y()
                .help(format!(
                    "{} · {}",
                    fmt::weekday(&d.date),
                    fmt::usd(d.totals.estimated_usd)
                ))
                .child(
                    el().w_full()
                        .h(h)
                        .radius(4.0)
                        .fill(if today { P.primary } else { P.input })
                        .hover(if today {
                            P.primary
                        } else {
                            Color::srgb(0x3a3a3a)
                        })
                        .motion(theme::DATA)
                        .transition(Transition::scale_anchor(0.0, Vec2::new(0.5, 1.0)))
                        .enter_delay(0.1 + i as f32 * 0.03),
                )
                .child(
                    text(fmt::weekday(&d.date))
                        .font(sans(10.5, if today { 600.0 } else { 460.0 }))
                        .color(if today { P.text } else { P.faint }),
                ),
        );
    }
    card("week")
        .padding(PAD)
        .gap(10.0)
        .child(
            row()
                .center_y()
                .child(label("Last 7 days"))
                .child(spacer())
                .child(
                    text(format!(
                        "{} requests",
                        fmt::count(snap.week.totals.requests)
                    ))
                    .font(num(11.5, 480.0))
                    .color(P.faint),
                ),
        )
        .child(bars)
}

fn top_models(snap: &Snapshot) -> El {
    let mut models: Vec<_> = snap
        .today
        .by_provider_model
        .iter()
        .filter(|m| m.totals.requests > 0)
        .collect();
    models.sort_by(|a, b| b.totals.estimated_usd.total_cmp(&a.totals.estimated_usd));
    let total = snap.today.totals.estimated_usd.max(0.0001);
    let mut box_ = card("models").child(
        row()
            .px(PAD)
            .pt(12.0)
            .pb(4.0)
            .child(label("Top models today")),
    );
    if models.is_empty() {
        return box_.child(
            text("No requests yet today")
                .font(sans(12.5, 460.0))
                .color(P.faint)
                .px(PAD)
                .pb(12.0)
                .pt(4.0),
        );
    }
    for (i, m) in models.iter().take(5).enumerate() {
        let key = fmt::public_label(&m.key).unwrap_or("Model");
        let (provider, model) = key.split_once('/').unwrap_or(("", key));
        let share = (m.totals.estimated_usd / total).clamp(0.0, 1.0) as f32;
        box_ = box_.child(
            col()
                .key(format!("model-{i}-{key}"))
                .px(PAD)
                .py(9.0)
                .gap(6.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(provider_mark(provider, 14.0))
                        .child(
                            text(model.to_string())
                                .font(sans(12.5, 560.0))
                                .color(P.text)
                                .truncate(),
                        )
                        .child(spacer())
                        .child(
                            text(fmt::usd(m.totals.estimated_usd))
                                .font(num(12.5, 600.0))
                                .color(P.text),
                        ),
                )
                .child(meter(
                    &format!("model-share-{i}-{key}"),
                    share,
                    P.primary,
                    0.15 + i as f32 * 0.04,
                ))
                .child(
                    text(format!(
                        "{} requests · {} tokens",
                        fmt::count(m.totals.requests),
                        fmt::count(m.totals.total_tokens)
                    ))
                    .font(num(11.0, 460.0))
                    .color(P.faint),
                ),
        );
        if i + 1 < models.len().min(5) {
            box_ = box_.child(divider());
        }
    }
    box_.child(el().h(4.0))
}

/// A 4px track with a fill that grows in from the left and eases to new values.
fn meter(key: &str, frac: f32, color: Color, delay: f32) -> El {
    el().key(key.to_string())
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(P.accent)
        .child(
            el().key(format!("{key}-fill"))
                .w_frac(frac.clamp(0.0, 1.0))
                .h_full()
                .radius(2.0)
                .fill(color)
                .motion(theme::DATA)
                .transition(Transition::scale_anchor(0.0, Vec2::new(0.0, 0.5)))
                .enter_delay(delay),
        )
}

// ---------------------------------------------------------------- quotas

fn quotas(s: &State, snap: &Snapshot) -> Vec<El> {
    if snap.credentials.is_empty() {
        return vec![
            text("No accounts yet")
                .font(sans(12.5, 460.0))
                .color(P.faint)
                .py(20.0)
                .self_center(),
        ];
    }
    let mut unnamed = 0;
    snap.credentials
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let title = match c.display_name() {
                Some(name) => name.to_owned(),
                None => {
                    unnamed += 1;
                    format!("Account {unnamed}")
                }
            };
            account(s, c, i, title)
        })
        .collect()
}

/// A provider's logo with its name as the tooltip, or its initial on a tile when there's no logo.
fn provider_mark(id: &str, size: f32) -> El {
    let (name, logo) = providers::provider(id);
    let mark = match logo {
        Some(logo) => el().size(size, size).center().child(icon(logo, size)),
        None => el()
            .size(size, size)
            .radius(size * 0.28)
            .center()
            .fill(P.input)
            .child(
                text(name.chars().next().unwrap_or('?').to_string())
                    .font(sans(size * 0.6, 640.0))
                    .color(P.text_muted),
            ),
    };
    mark.help(name.clone()).label(name)
}

fn badge(t: &str, color: Color) -> El {
    el().px(7.0)
        .h(18.0)
        .radius(9.0)
        .center()
        .fill(color.alpha(0.12))
        .child(text(t.to_string()).font(sans(10.5, 600.0)).color(color))
}

fn account(s: &State, c: &Credential, position: usize, title: String) -> El {
    let now = s.now;
    let fallback = format!("row-{position}");
    let id = fmt::public_label(&c.auth_index).unwrap_or(&fallback);
    let status = if c.disabled {
        Some(badge("Disabled", P.faint))
    } else if c.has_problem() {
        Some(badge("Error", P.danger_text))
    } else if c.cooling_down() {
        Some(badge("Cooling down", P.warning))
    } else {
        None
    };
    let recent: i64 = c.recent_requests.iter().map(|b| b.success + b.failed).sum();
    let mut head = row()
        .gap(8.0)
        .center_y()
        .child(provider_mark(&c.provider_id(), 18.0))
        .child(
            text(title.clone())
                .font(sans(13.0, 600.0))
                .color(P.text)
                .truncate(),
        );
    if let Some(status) = status {
        head = head.child(status);
    }
    let check = s.quota_checks.get(&c.auth_index).copied();
    let checking = check == Some(QuotaCheck::Checking);
    let failed = matches!(check, Some(QuotaCheck::Failed(at)) if now - at < 10);
    let updated = matches!(check, Some(QuotaCheck::Updated(at)) if now - at < 4);
    let (info, color) = if checking {
        ("Checking".into(), P.text_muted)
    } else if failed {
        ("Failed".into(), P.danger_text)
    } else {
        (format!("{} in 3h", fmt::count(recent)), P.faint)
    };
    head = head
        .child(spacer())
        .child(text(info).font(num(11.0, 460.0)).color(color));
    if c.quota_provider().is_some() {
        let index = c.auth_index.clone();
        let mut help = if failed {
            "Refresh failed. Click to retry.".to_string()
        } else {
            format!("Refresh quota for {title}")
        };
        if let Some(at) = c.quota_capacity.as_ref().and_then(|q| q.timestamp()) {
            help.push_str(&format!(" · Updated {}", fmt::ago(at, now)));
        }
        let glyph = if updated {
            &icons::TICK02
        } else {
            &icons::REFRESH01
        };
        let tint = if updated {
            P.success
        } else if failed {
            P.danger_text
        } else if checking {
            P.primary
        } else {
            P.text_muted
        };
        head = head.child(
            el().key(format!("refresh-quota-{id}"))
                .size(24.0, 24.0)
                .min_w(24.0)
                .my(-3.0)
                .mr(-5.0)
                .center()
                .radius(6.0)
                .hover(P.secondary)
                .role("button")
                .label(help.clone())
                .help(help)
                .disabled(checking)
                .focusable(true)
                .child(
                    icon(glyph, 14.0)
                        .key(format!("quota-glyph-{id}-{updated}"))
                        .color(tint)
                        .rotate(if checking { std::f32::consts::TAU } else { 0.0 })
                        .rotate_motion(theme::TURN),
                )
                .on_press(move |s: &mut State| s.refresh_quota(&index)),
        );
    }

    let mut box_ = card(format!("acct-{id}"))
        .padding(PAD)
        .gap(10.0)
        .opacity(if c.disabled { 0.6 } else { 1.0 })
        .child(head);
    let (provider_name, _) = providers::provider(&c.provider_id());
    box_ = box_.child(
        text(provider_name)
            .font(sans(11.5, 460.0))
            .color(P.faint)
            .truncate()
            .mt(-6.0),
    );
    let cap = c.quota_capacity.as_ref();
    let windows: Vec<&Window> = cap
        .map(|q| q.windows.iter().filter(|w| w.known).collect())
        .unwrap_or_default();
    if windows.is_empty() {
        // Provider errors can include the credential's email or filename.
        let note = if cap.is_some_and(|q| q.last_error.is_some()) {
            "Quota unavailable"
        } else {
            "No quota data"
        };
        return box_.child(text(note).font(sans(12.0, 460.0)).color(P.faint).wrap());
    }
    for (i, w) in windows.iter().enumerate() {
        let left = w.remaining_percent.clamp(0.0, 100.0);
        let reset = w
            .reset_at
            .as_deref()
            .and_then(fmt::parse_time)
            .map(|t| format!("resets {}", fmt::until(t, now)));
        let mut line = row()
            .gap(6.0)
            .center_y()
            .child(
                text(fmt::public_label(&w.label).unwrap_or("Quota").to_owned())
                    .font(sans(12.0, 520.0))
                    .color(P.text_muted)
                    .truncate(),
            )
            .child(spacer());
        if let Some(reset) = reset {
            line = line.child(text(reset).font(sans(11.0, 460.0)).color(P.faint));
        }
        line = line.child(
            text(format!("{left:.0}% left"))
                .font(num(12.0, 600.0))
                .color(theme::remaining_color(left)),
        );
        box_ = box_.child(
            col()
                .key(format!("win-{id}-{}", w.id))
                .gap(6.0)
                .child(line)
                .child(meter(
                    &format!("q-{id}-{}", w.id),
                    (left / 100.0) as f32,
                    theme::remaining_color(left),
                    0.12 + i as f32 * 0.05,
                )),
        );
    }
    box_
}

// ---------------------------------------------------------------- keys

fn keys(s: &State, snap: &Snapshot) -> Vec<El> {
    if snap.keys.is_empty() {
        return vec![
            text("No client keys yet")
                .font(sans(12.5, 460.0))
                .color(P.faint)
                .py(20.0)
                .self_center(),
        ];
    }
    let total: f64 = snap.keys.iter().map(|k| k.today_usd).sum();
    let summary = row()
        .key("keys-summary")
        .px(2.0)
        .center_y()
        .child(label(format!("{} keys", snap.keys.len())))
        .child(spacer())
        .child(
            text(format!("{} today", fmt::usd(total)))
                .font(num(11.5, 520.0))
                .color(P.text_muted),
        );
    let mut out = vec![summary];
    out.extend(snap.keys.iter().map(|k| key_row(s, k)));
    out
}

fn key_row(s: &State, k: &ClientKey) -> El {
    let revealed = s.revealed.as_deref() == Some(k.id.as_str());
    let raw = revealed.then(|| s.raw_keys.get(&k.id)).flatten();
    let copied = s.copied.as_deref() == Some(k.id.as_str());
    let shown = match (revealed, raw) {
        (true, Some(raw)) => raw.clone(),
        (true, None) => "Loading".into(),
        _ => k.masked_key.clone(),
    };
    let status = if k.blocked {
        Some(badge("Blocked", P.danger_text))
    } else if k.disabled {
        Some(badge("Disabled", P.faint))
    } else {
        None
    };
    let mut head = row().gap(8.0).center_y().child(
        text(fmt::public_label(&k.name).unwrap_or("API key").to_owned())
            .font(sans(13.0, 600.0))
            .color(P.text)
            .truncate(),
    );
    if let Some(status) = status {
        head = head.child(status);
    }
    let spend = if k.daily_limit_usd > 0.0 {
        format!(
            "{} of {}",
            fmt::usd(k.today_usd),
            fmt::usd(k.daily_limit_usd)
        )
    } else {
        fmt::usd(k.today_usd)
    };
    head = head
        .child(spacer())
        .child(text(spend).font(num(12.5, 600.0)).color(P.text));

    let (id_eye, id_copy) = (k.id.clone(), k.id.clone());
    let key_line = row()
        .key(format!("key-line-{}", k.id))
        .h(30.0)
        .pl(10.0)
        .pr(3.0)
        .gap(2.0)
        .center_y()
        .radius(8.0)
        .fill(P.muted)
        .border(1.0, P.border)
        .child(
            text(shown)
                .key(format!("key-text-{}-{revealed}", k.id))
                .font(mono(11.5))
                .color(if revealed { P.text } else { P.text_muted })
                .truncate_middle()
                .transition(Transition::opacity())
                .selectable(revealed),
        )
        .child(spacer())
        .child(
            small_button(
                format!("eye-{}", k.id),
                if revealed {
                    &icons::VIEW_OFF_SLASH
                } else {
                    &icons::VIEW
                },
                if revealed { "Hide key" } else { "Show key" },
                P.text_muted,
            )
            .on_press(move |s: &mut State| s.reveal(&id_eye)),
        )
        .child(
            small_button(
                format!("copy-{}-{copied}", k.id),
                if copied {
                    &icons::TICK02
                } else {
                    &icons::COPY01
                },
                if copied { "Copied" } else { "Copy key" },
                if copied { P.success } else { P.text_muted },
            )
            .on_press(move |s: &mut State, tx: &mut Tx| s.copy_key(&id_copy, tx)),
        );

    let mut box_ = card(format!("key-{}", k.id))
        .padding(12.0)
        .gap(9.0)
        .child(head)
        .child(key_line);
    if k.daily_limit_usd > 0.0 {
        let used = k.today_usd / k.daily_limit_usd;
        box_ = box_.child(meter(
            &format!("budget-{}", k.id),
            used as f32,
            theme::budget_color(used),
            0.15,
        ));
    }
    box_.child(
        text(format!(
            "{} requests · {} tokens today",
            fmt::count(k.today_requests),
            fmt::count(k.today_tokens)
        ))
        .font(num(11.0, 460.0))
        .color(P.faint),
    )
}

fn small_button(key: String, glyph: &'static Icon, label: &'static str, color: Color) -> El {
    el().key(key)
        .size(24.0, 24.0)
        .radius(6.0)
        .center()
        .hover(P.secondary)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .transition(Transition::scale(0.6).combined(Transition::opacity()))
        .motion(theme::POP)
        .child(icon(glyph, 14.0).color(color))
}

// ---------------------------------------------------------------- settings

fn settings(s: &State) -> El {
    let field = |key: &'static str, name: &'static str, input: El| {
        col().key(key).gap(6.0).child(label(name)).child(
            row()
                .h(34.0)
                .px(10.0)
                .center_y()
                .radius(8.0)
                .fill(P.muted)
                .border(1.0, P.input)
                .child(input.grow(1.0)),
        )
    };
    let server = text_input(&s.server, sans(12.5, 480.0))
        .key("server")
        .label("Server")
        .single_line()
        .color(P.text)
        .placeholder("lame-proxy.example.com", P.faint)
        .on_edit(|s: &mut State| &mut s.server)
        .on_submit(|s: &mut State, _: &mut Tx| s.save_settings());
    let key = text_input(&s.key, mono(12.0))
        .key("key")
        .label("Management key")
        .single_line()
        .secure()
        .color(P.text)
        .placeholder("Paste your management key", P.faint)
        .on_edit(|s: &mut State| &mut s.key)
        .on_submit(|s: &mut State, _: &mut Tx| s.save_settings());

    let error = match &s.conn {
        Conn::Rejected(msg) | Conn::Failed(msg) => Some(msg.clone()),
        _ => None,
    };
    let mut connection = card("connection")
        .padding(PAD)
        .gap(12.0)
        .child(field("server-field", "Server", server))
        .child(field("key-field", "Management key", key));
    if let Some(error) = error {
        connection = connection.child(
            text(
                fmt::public_label(&error)
                    .unwrap_or("Connection failed")
                    .to_owned(),
            )
            .key("settings-error")
            .font(sans(12.0, 500.0))
            .color(P.danger_text)
            .wrap()
            .transition(Transition::opacity()),
        );
    }
    connection = connection.child(button("save", "Save", true, |s: &mut State, _| {
        s.save_settings()
    }));

    let options = card("options")
        .child(switch_row(
            "login",
            "Open at login",
            s.launch_at_login,
            |s: &mut State, _| s.toggle_login(),
        ))
        .child(divider())
        .child(switch_row(
            "spend",
            "Show spend in menu bar",
            s.show_spend,
            |s: &mut State, _| s.toggle_show_spend(),
        ));

    let quit = row()
        .key("quit")
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .hover(P.secondary)
        .role("button")
        .label("Quit Vibe Proxy")
        .focusable(true)
        .child(icon(&icons::LOGOUT01, 15.0).color(P.text_muted))
        .child(
            text("Quit Vibe Proxy")
                .font(sans(12.5, 520.0))
                .color(P.text_muted),
        )
        .on_press(|_: &mut State, tx: &mut Tx| tx.quit());

    let mut c = col()
        .key(format!("settings-{}", s.opens))
        .w_full()
        .px(PAD)
        .pt(4.0)
        .pb(PAD)
        .gap(10.0);
    for (i, item) in [connection, options, quit].into_iter().enumerate() {
        c = c.child(
            item.transition(Transition::offset(0.0, 8.0).combined(Transition::opacity()))
                .enter_delay(i as f32 * STAGGER),
        );
    }
    col()
        .key("settings")
        .grow(1.0)
        .min_h(0.0)
        .transition(Transition::move_edge(Edge::Trailing).combined(Transition::opacity()))
        .child(
            col()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(c),
        )
}

fn button(key: &'static str, t: &'static str, primary: bool, on: fn(&mut State, &mut Tx)) -> El {
    let (fill, hover, color) = if primary {
        (P.primary_solid, P.primary, Color::WHITE)
    } else {
        (P.secondary, P.input, P.text)
    };
    el().key(key)
        .h(34.0)
        .px(14.0)
        .radius(8.0)
        .center()
        .fill(fill)
        .hover(hover)
        .role("button")
        .label(t)
        .focusable(true)
        .child(text(t).font(sans(12.5, 600.0)).color(color))
        .on_press(on)
}

fn switch_row(key: &'static str, t: &'static str, on: bool, toggle: fn(&mut State, &mut Tx)) -> El {
    let knob = el()
        .key(format!("{key}-knob"))
        .size(14.0, 14.0)
        .radius(7.0)
        .fill(Color::WHITE)
        .motion(SWITCH);
    let track = row()
        .key(format!("{key}-track"))
        .w(30.0)
        .h(18.0)
        .px(2.0)
        .radius(9.0)
        .center_y()
        .fill(if on { P.primary_solid } else { P.input })
        .motion(SWITCH)
        .child(if on { spacer() } else { el() })
        .child(knob);
    row()
        .key(key)
        .h(44.0)
        .px(PAD)
        .center_y()
        .role("switch")
        .label(t)
        .checked(on)
        .focusable(true)
        .child(text(t).font(sans(12.5, 520.0)).color(P.text))
        .child(spacer())
        .child(track)
        .on_press(toggle)
}

const SWITCH: Spring = Spring::new(0.3, 0.08);
