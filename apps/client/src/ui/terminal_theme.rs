use pm_native_terminal::{renderer::Tint, theme::Theme, vt::Rgb};
use serde_json::Value;
use std::sync::OnceLock;

#[path = "../../../../crates/pm-daemon/src/terminal_theme.rs"]
mod schema;
pub use schema::{TERMINAL_THEME_MAX_BYTES as MAX_BYTES, USER_TERMINAL_THEME_KEY};

const HEX_RGB_DIGITS: usize = 6;
const HEX_ALPHA_START: usize = 7;
const RGBA_LENGTH: usize = 9;
const CHANNEL_MAX: f32 = 255.0;

const SOURCE: &str =
    include_str!("../../../../packages/client-core/src/theme/builtinTerminalThemes.json");
pub const ANSI: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
];
pub fn bundled() -> &'static Vec<Value> {
    static VALUES: OnceLock<Vec<Value>> = OnceLock::new();
    VALUES.get_or_init(|| {
        serde_json::from_str(SOURCE).expect("bundled terminal themes must be valid JSON")
    })
}
pub fn builtin() -> &'static Value {
    &bundled()[0]
}
pub fn normalize(input: &[u8]) -> Result<Value, String> {
    schema::normalize_terminal_theme(input)
        .map(|(theme, _)| serde_json::to_value(theme).expect("validated theme is serializable"))
        .map_err(|error| error.to_string())
}
pub fn current(stored: Option<&str>) -> Value {
    stored
        .and_then(|s| normalize(s.as_bytes()).ok())
        .unwrap_or_else(|| builtin().clone())
}
fn rgb(raw: &str) -> Rgb {
    let value = u32::from_str_radix(
        raw.trim_start_matches('#')
            .get(..HEX_RGB_DIGITS)
            .unwrap_or_default(),
        16,
    )
    .unwrap_or_default();
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}
fn color(value: &Value, key: &str) -> Rgb {
    let fallback = &builtin()["colors"][key];
    let raw = value
        .get("colors")
        .and_then(|c| c.get(key))
        .unwrap_or(fallback);
    rgb(raw.as_str().unwrap_or_default())
}
const PALETTE_COUNT: usize = 256;
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
const GRAYSCALE_START: usize = 232;
const GRAYSCALE_BASE: usize = 8;
const GRAYSCALE_STEP: usize = 10;
fn default_extended(index: usize) -> Rgb {
    if index >= GRAYSCALE_START {
        let channel = (GRAYSCALE_BASE + (index - GRAYSCALE_START) * GRAYSCALE_STEP) as u8;
        Rgb {
            r: channel,
            g: channel,
            b: channel,
        }
    } else {
        let offset = index - ANSI.len();
        let side = CUBE_LEVELS.len();
        Rgb {
            r: CUBE_LEVELS[offset / (side * side)],
            g: CUBE_LEVELS[(offset / side) % side],
            b: CUBE_LEVELS[offset % side],
        }
    }
}
/// The theme's background, which a terminal shows before its first frame.
pub fn background(value: &Value) -> iced::Color {
    let rgb = color(value, "background");
    iced::Color::from_rgb8(rgb.r, rgb.g, rgb.b)
}

pub fn native(value: &Value) -> Theme {
    let extended = value["colors"]["extendedAnsi"].as_array();
    Theme {
        foreground: color(value, "foreground"),
        background: color(value, "background"),
        cursor: color(value, "cursor"),
        palette: ANSI
            .iter()
            .map(|key| color(value, key))
            .chain((ANSI.len()..PALETTE_COUNT).map(|index| {
                extended
                    .and_then(|values| values.get(index - ANSI.len()))
                    .and_then(Value::as_str)
                    .map(rgb)
                    .unwrap_or_else(|| default_extended(index))
            }))
            .collect(),
    }
}
pub fn selection(value: &Value) -> Tint {
    Tint {
        color: color(value, "selectionBackground"),
        alpha: value["colors"]["selectionBackground"]
            .as_str()
            .filter(|raw| raw.len() == RGBA_LENGTH)
            .and_then(|raw| u8::from_str_radix(&raw[HEX_ALPHA_START..], 16).ok())
            .map_or(1.0, |alpha| alpha as f32 / CHANNEL_MAX),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_terminal_before_its_first_frame_shows_the_theme_background() {
        let theme = super::builtin();
        let rgb = super::native(theme).background;
        assert_eq!(
            super::background(theme),
            iced::Color::from_rgb8(rgb.r, rgb.g, rgb.b)
        );
    }

    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn cancelling_extended_palette_restores_fresh_terminal_colors() {
        const EXTENDED_COUNT: u16 = 240;
        let mut vt = pm_native_terminal::vt::Vt::new(EXTENDED_COUNT, 2).unwrap();
        let text = (16..256)
            .map(|index| format!("\x1b[38;5;{index}mx"))
            .collect::<String>();
        vt.write(text.as_bytes());
        let baseline = vt.update().unwrap();
        let colors: Vec<_> = (0..EXTENDED_COUNT)
            .map(|index| baseline.cell(index, 0).fg)
            .collect();
        let mut custom = builtin().clone();
        custom["colors"]["extendedAnsi"] = serde_json::json!(vec!["#123456"; 240]);
        vt.set_theme(&native(&custom));
        assert_eq!(
            vt.update().unwrap().cell(0, 0).fg,
            Rgb {
                r: 18,
                g: 52,
                b: 86
            }
        );
        vt.set_theme(&native(builtin()));
        let restored = vt.update().unwrap();
        for index in 0..EXTENDED_COUNT {
            assert_eq!(
                restored.cell(index, 0).fg,
                colors[index as usize],
                "ANSI {}",
                index + 16
            );
        }
    }
    #[test]
    fn stored_themes_are_strict_and_bundled_palettes_are_valid() {
        for value in bundled() {
            assert_eq!(
                normalize(&serde_json::to_vec(value).unwrap()).unwrap(),
                *value
            );
        }
        let mut invalid = builtin().clone();
        invalid["colors"]["background"] = serde_json::json!("invalid");
        assert_eq!(current(Some(&invalid.to_string())), *builtin());
        invalid = builtin().clone();
        invalid["unknown"] = serde_json::json!(true);
        assert!(normalize(invalid.to_string().as_bytes()).is_err());
    }
    #[test]
    fn selection_alpha_and_extended_palette_reach_the_renderer() {
        let mut value = builtin().clone();
        value["colors"]["selectionBackground"] = serde_json::json!("#12345680");
        value["colors"]["extendedAnsi"] = serde_json::json!(vec!["#abcdef"; 240]);
        let validated = normalize(value.to_string().as_bytes()).unwrap();
        let theme = native(&validated);
        assert_eq!(theme.palette.len(), 256);
        assert_eq!(
            theme.palette[255],
            Rgb {
                r: 171,
                g: 205,
                b: 239
            }
        );
        assert!((selection(&validated).alpha - 128.0 / 255.0).abs() < f32::EPSILON);
    }
    #[test]
    fn default_palette_comes_from_the_shared_theme() {
        let value = builtin();
        let theme = native(value);
        assert_eq!(
            theme.background,
            Rgb {
                r: 11,
                g: 14,
                b: 20
            }
        );
        assert_eq!(
            theme.cursor,
            Rgb {
                r: 255,
                g: 178,
                b: 36
            }
        );
        assert_eq!(theme.palette.len(), PALETTE_COUNT);
        assert_eq!(value["colors"].as_object().unwrap().len(), 22);
    }
}
