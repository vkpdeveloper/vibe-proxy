//! The Management Center's dark palette and type (`management-center/src/styles/tailwind.css`).
//! The web app is dark only, so the panel is too.

use std::sync::LazyLock;

use rune::tok::motion;
use rune::{Color, Spring, TextStyle};

pub struct Palette {
    pub bg: Color,
    pub card: Color,
    pub muted: Color,
    pub secondary: Color,
    pub accent: Color,
    pub border: Color,
    pub input: Color,
    pub text: Color,
    pub text_muted: Color,
    pub faint: Color,
    pub primary: Color,
    pub primary_solid: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub danger_text: Color,
}

/// Built once: `Color` stores linear sRGB, so hex values decode at runtime.
pub static P: LazyLock<Palette> = LazyLock::new(|| Palette {
    bg: Color::srgb(0x000000),
    card: Color::srgb(0x0a0a0a),
    muted: Color::srgb(0x141414),
    secondary: Color::srgb(0x161616),
    accent: Color::srgb(0x1a1a1a),
    border: Color::srgb(0x1f1f1f),
    input: Color::srgb(0x2a2a2a),
    text: Color::srgb(0xededed),
    text_muted: Color::srgb(0x8f8f8f),
    faint: Color::srgb(0x808080),
    primary: Color::srgb(0x8b5cf6),
    primary_solid: Color::srgb(0x7c3aed),
    success: Color::srgb(0x3ecf8e),
    warning: Color::srgb(0xf5b74e),
    danger: Color::srgb(0xf2555a),
    danger_text: Color::srgb(0xff7b80),
});

/// The web app's 150-200 ms ease-out, as springs: quick, no overshoot for data, a little life
/// for things the pointer moves.
pub const DATA: Spring = Spring::new(0.45, 0.0);
pub const GLIDE: Spring = motion::GLIDE;
pub const POP: Spring = Spring::new(0.32, 0.12);
/// One full turn of the refresh icon: quick, with a little settle at the end.
pub const TURN: Spring = Spring::new(0.7, 0.12);

pub const SANS: &str = "Mona Sans";
pub const MONO: &str = "Fragment Mono";

pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/MonaSans-Variable.ttf"),
    include_bytes!("../assets/fonts/FragmentMono-Regular.ttf"),
];

/// Tabular figures so numbers don't jitter as they roll.
const TNUM: &str = "'tnum' 1";

pub fn sans(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub fn num(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features(TNUM)
}

pub fn mono(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0).mono()
}

/// Remaining-quota colour, as `QuotaMeter.tsx`: 30% and up is fine, under 10% is critical.
pub fn remaining_color(remaining: f64) -> Color {
    if remaining >= 30.0 {
        P.success
    } else if remaining >= 10.0 {
        P.warning
    } else {
        P.danger
    }
}

/// Success-rate colour, as the dashboard's: 95% green, 80% amber, red below.
pub fn rate_color(rate: f64) -> Color {
    if rate >= 95.0 {
        P.success
    } else if rate >= 80.0 {
        P.warning
    } else {
        P.danger
    }
}

/// Budget colour for a key's daily limit: amber from 80%, red at the limit.
pub fn budget_color(used_fraction: f64) -> Color {
    if used_fraction >= 1.0 {
        P.danger
    } else if used_fraction >= 0.8 {
        P.warning
    } else {
        P.success
    }
}
