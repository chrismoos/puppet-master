use iced::Color;
use pm_native_terminal::{theme::Theme, vt::Rgb};

const ANSI_BLACK: usize = 0;
const ANSI_RED: usize = 1;
const ANSI_GREEN: usize = 2;
const ANSI_YELLOW: usize = 3;
const ANSI_BLUE: usize = 4;
const ANSI_MAGENTA: usize = 5;
const ANSI_CYAN: usize = 6;
const ANSI_BRIGHT: usize = 8;
const CHANNEL_MAX: f64 = 255.0;
const CONTRAST_OFFSET: f64 = 0.05;
const TOKEN_FLOOR: f64 = 3.0;
const TEXT_FLOOR: f64 = 4.5;
const WASH_ALLOWANCE: f64 = 0.35;
const WASH_MIN_PERCENT: u32 = 4;
const WASH_MAX_PERCENT: u32 = 16;
const PERCENT: f64 = 100.0;
const RESOLVE_STEPS: u32 = 20;
const GUTTER_WEIGHT: f64 = 0.5;
const HUNK_WEIGHT: f64 = 0.65;
const LINE_WEIGHT: f64 = 0.2;
const HOVER_WEIGHT: f64 = 0.07;
const WASH_HOVER_CAP: f64 = 0.32;
const SRGB_LINEAR_THRESHOLD: f64 = 0.04045;
const SRGB_LINEAR_SCALE: f64 = 12.92;
const SRGB_OFFSET: f64 = 0.055;
const SRGB_SCALE: f64 = 1.055;
const SRGB_EXPONENT: f64 = 2.4;
const LUMA_RED: f64 = 0.2126;
const LUMA_GREEN: f64 = 0.7152;
const LUMA_BLUE: f64 = 0.0722;
fn mix(color: Rgb, base: Rgb, weight: f64) -> Rgb {
    let channel =
        |a: u8, b: u8| (f64::from(a) * weight + f64::from(b) * (1.0 - weight)).round() as u8;
    Rgb {
        r: channel(color.r, base.r),
        g: channel(color.g, base.g),
        b: channel(color.b, base.b),
    }
}
fn luminance(color: Rgb) -> f64 {
    let linear = |value: u8| {
        let value = f64::from(value) / CHANNEL_MAX;
        if value <= SRGB_LINEAR_THRESHOLD {
            value / SRGB_LINEAR_SCALE
        } else {
            ((value + SRGB_OFFSET) / SRGB_SCALE).powf(SRGB_EXPONENT)
        }
    };
    LUMA_RED * linear(color.r) + LUMA_GREEN * linear(color.g) + LUMA_BLUE * linear(color.b)
}
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + CONTRAST_OFFSET) / (a.min(b) + CONTRAST_OFFSET)
}
fn wash_weight(hue: Rgb, background: Rgb, foreground: Rgb, ceiling: f64) -> f64 {
    for step in ((WASH_MIN_PERCENT + 1)..=WASH_MAX_PERCENT).rev() {
        let color = mix(hue, background, f64::from(step) / PERCENT);
        if contrast(foreground, color) >= ceiling {
            return f64::from(step) / PERCENT;
        }
    }
    f64::from(WASH_MIN_PERCENT) / PERCENT
}
/// The first candidate that clears the token floor against every surface,
/// or the best of them blended toward `anchor` until one does.
fn resolve(candidates: &[Rgb], surfaces: &[Rgb], anchor: Rgb) -> Rgb {
    let worst = |color: Rgb| {
        surfaces
            .iter()
            .map(|surface| contrast(color, *surface))
            .fold(f64::INFINITY, f64::min)
    };
    if let Some(&clear) = candidates
        .iter()
        .find(|&&candidate| worst(candidate) >= TOKEN_FLOOR)
    {
        return clear;
    }
    let Some(best) = candidates
        .iter()
        .copied()
        .reduce(|a, b| if worst(a) >= worst(b) { a } else { b })
    else {
        return anchor;
    };
    for step in 1..=RESOLVE_STEPS {
        let color = mix(anchor, best, f64::from(step) / f64::from(RESOLVE_STEPS));
        if worst(color) >= TOKEN_FLOOR {
            return color;
        }
    }
    anchor
}

/// The highlight roles the review stylesheet colors code with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Comment,
    Keyword,
    String,
    Number,
    Title,
    Type,
    Meta,
}

impl Role {
    pub const ALL: [Role; 7] = [
        Role::Comment,
        Role::Keyword,
        Role::String,
        Role::Number,
        Role::Title,
        Role::Type,
        Role::Meta,
    ];

    /// The ANSI slot each role prefers, since palettes disagree about which
    /// intensity half carries a legible color.
    fn slots(self) -> [usize; 2] {
        let normal = match self {
            Role::Comment => ANSI_BLACK,
            Role::Keyword => ANSI_MAGENTA,
            Role::String => ANSI_GREEN,
            Role::Number => ANSI_CYAN,
            Role::Title => ANSI_BLUE,
            Role::Type => ANSI_YELLOW,
            Role::Meta => ANSI_RED,
        };
        [normal + ANSI_BRIGHT, normal]
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, PartialEq)]
pub struct Surface {
    pub background: Color,
    pub foreground: Color,
    pub gutter: Color,
    pub hunk: Color,
    pub line: Color,
    pub row_hover: Color,
    pub add_background: Color,
    pub delete_background: Color,
    pub add_hover: Color,
    pub delete_hover: Color,
    tokens: [Color; Role::ALL.len()],
}
impl Surface {
    pub fn token(&self, role: Role) -> Color {
        self.tokens[role.index()]
    }

    pub fn of(theme: &Theme) -> Self {
        let (fg, bg) = (theme.foreground, theme.background);
        let ceiling = TEXT_FLOOR.min(contrast(fg, bg) - WASH_ALLOWANCE);
        let add = theme.palette[ANSI_GREEN];
        let delete = theme.palette[ANSI_RED];
        let add_weight = wash_weight(add, bg, fg, ceiling);
        let delete_weight = wash_weight(delete, bg, fg, ceiling);
        let add_background = mix(add, bg, add_weight);
        let delete_background = mix(delete, bg, delete_weight);
        let surfaces = [bg, add_background, delete_background];
        let color = |color: Rgb| Color::from_rgb8(color.r, color.g, color.b);
        Self {
            background: color(bg),
            foreground: color(fg),
            gutter: color(resolve(&[mix(fg, bg, GUTTER_WEIGHT)], &surfaces, fg)),
            hunk: color(resolve(&[mix(fg, bg, HUNK_WEIGHT)], &surfaces, fg)),
            line: color(mix(fg, bg, LINE_WEIGHT)),
            row_hover: color(mix(fg, bg, HOVER_WEIGHT)),
            add_background: color(add_background),
            delete_background: color(delete_background),
            add_hover: color(mix(add, bg, (add_weight * 2.0).min(WASH_HOVER_CAP))),
            delete_hover: color(mix(delete, bg, (delete_weight * 2.0).min(WASH_HOVER_CAP))),
            tokens: Role::ALL.map(|role| {
                let candidates = role.slots().map(|slot| theme.palette[slot]);
                color(resolve(&candidates, &surfaces, fg))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_surface_colors_match_the_browser_for_every_bundled_palette() {
        let references: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/code-surface.json")).unwrap();
        let hex = |color: Color| {
            format!(
                "#{:02x}{:02x}{:02x}",
                (f64::from(color.r) * CHANNEL_MAX).round() as u8,
                (f64::from(color.g) * CHANNEL_MAX).round() as u8,
                (f64::from(color.b) * CHANNEL_MAX).round() as u8
            )
        };
        for theme in super::super::terminal_theme::bundled() {
            let reference = references
                .as_array()
                .unwrap()
                .iter()
                .find(|value| value["name"] == theme["name"])
                .unwrap();
            let colors = Surface::of(&super::super::terminal_theme::native(theme));
            for (key, color) in [
                ("background", colors.background),
                ("foreground", colors.foreground),
                ("gutter", colors.gutter),
                ("hunk", colors.hunk),
                ("line", colors.line),
                ("rowHover", colors.row_hover),
                ("addBackground", colors.add_background),
                ("delBackground", colors.delete_background),
                ("addHoverBackground", colors.add_hover),
                ("delHoverBackground", colors.delete_hover),
            ] {
                assert_eq!(
                    hex(color),
                    reference[key].as_str().unwrap(),
                    "{} {key}",
                    theme["name"]
                );
            }
            for (role, key) in Role::ALL.into_iter().zip([
                "comment", "keyword", "string", "number", "title", "type", "meta",
            ]) {
                assert_eq!(
                    hex(colors.token(role)),
                    reference["tokens"][key].as_str().unwrap(),
                    "{} token {key}",
                    theme["name"]
                );
            }
        }
    }

    #[test]
    fn a_token_slot_that_is_the_background_is_lifted_until_it_reads() {
        let solarized = super::super::terminal_theme::bundled()
            .iter()
            .find(|theme| theme["name"] == "Solarized Dark")
            .unwrap();
        let theme = super::super::terminal_theme::native(solarized);
        assert_eq!(theme.palette[ANSI_BLACK + ANSI_BRIGHT], theme.background);
        let comment = Surface::of(&theme).token(Role::Comment);
        let rgb = |color: Color| Rgb {
            r: (f64::from(color.r) * CHANNEL_MAX).round() as u8,
            g: (f64::from(color.g) * CHANNEL_MAX).round() as u8,
            b: (f64::from(color.b) * CHANNEL_MAX).round() as u8,
        };
        let readable = contrast(rgb(comment), theme.background);
        assert!(readable >= TOKEN_FLOOR);
        assert!(readable < contrast(theme.foreground, theme.background));
    }
}
