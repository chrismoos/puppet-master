use iced::{window, Point, Size};

pub const DEFAULT: Size = Size::new(1280.0, 820.0);
const FILE: &str = "client-window-size.json";
const POSITION_FILE: &str = "client-window-position.json";
const MODE_FILE: &str = "client-window-mode.json";
const MIN_VISIBLE_WIDTH: f32 = 120.0;
const TITLE_BAR_HEIGHT: f32 = 48.0;
const MIN_WIDTH: f32 = 320.0;
const MIN_HEIGHT: f32 = 240.0;
const MAX_DIMENSION: f32 = 16_384.0;

fn valid(size: Size) -> bool {
    (MIN_WIDTH..=MAX_DIMENSION).contains(&size.width)
        && (MIN_HEIGHT..=MAX_DIMENSION).contains(&size.height)
}

fn decode(value: &str) -> Option<Size> {
    let (width, height) = serde_json::from_str(value).ok()?;
    let size = Size::new(width, height);
    valid(size).then_some(size)
}

pub fn load() -> Size {
    super::local_preferences::read(FILE, "")
        .as_deref()
        .and_then(decode)
        .unwrap_or(DEFAULT)
}

pub fn save(size: Size) {
    if valid(size) {
        if let Ok(value) = serde_json::to_string(&(size.width, size.height)) {
            super::local_preferences::write(FILE, "", &value);
        }
    }
}

fn decode_position(value: &str) -> Option<Point> {
    let (x, y): (f32, f32) = serde_json::from_str(value).ok()?;
    (x.is_finite() && y.is_finite()).then_some(Point::new(x, y))
}

fn load_position() -> Option<Point> {
    super::local_preferences::read(POSITION_FILE, "")
        .as_deref()
        .and_then(decode_position)
}

fn keep_visible(position: Point, window: Size, monitor: Size) -> Point {
    let visible_width = window.width.min(monitor.width).min(MIN_VISIBLE_WIDTH);
    Point::new(
        position
            .x
            .clamp(visible_width - window.width, monitor.width - visible_width),
        position
            .y
            .clamp(0.0, (monitor.height - TITLE_BAR_HEIGHT).max(0.0)),
    )
}

fn restore_position(window: Size, monitor: Size) -> Point {
    let point = load_position().unwrap_or(Point::ORIGIN);
    keep_visible(point, window, monitor)
}

pub fn position() -> window::Position {
    if load_position().is_some() {
        window::Position::SpecificWith(restore_position)
    } else {
        window::Position::default()
    }
}

pub fn save_position(position: Option<Point>) {
    let Some(position) = position else {
        return;
    };
    if let Ok(value) = serde_json::to_string(&(position.x, position.y)) {
        super::local_preferences::write(POSITION_FILE, "", &value);
    }
}

/// Whether the window last left fullscreen or zoomed. Its size and position
/// stay those of the plain window, so leaving either returns it there.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mode {
    pub fullscreen: bool,
    pub maximized: bool,
}

pub fn load_mode() -> Mode {
    super::local_preferences::read(MODE_FILE, "")
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

fn save_mode(mode: Mode) {
    if let Ok(value) = serde_json::to_string(&mode) {
        super::local_preferences::write(MODE_FILE, "", &value);
    }
}

/// What to remember of a window: its mode always, and its size and position
/// only while it is a plain window, since a fullscreen or zoomed frame is
/// not where it should return to. A hidden window is left as remembered.
fn remember(size: Size, position: Option<Point>, mode: window::Mode, maximized: bool) {
    let mode = match mode {
        window::Mode::Hidden => return,
        window::Mode::Fullscreen => Mode {
            fullscreen: true,
            maximized: false,
        },
        window::Mode::Windowed => Mode {
            fullscreen: false,
            maximized,
        },
    };
    if !mode.fullscreen && !mode.maximized {
        save(size);
        save_position(position);
    }
    save_mode(mode);
}

/// Reads the window's mode, zoom and position and remembers them with `size`.
pub fn persist(window: window::Id, size: Size) -> iced::Task<()> {
    window::mode(window).then(move |mode| {
        window::is_maximized(window).then(move |maximized| {
            window::position(window).map(move |position| remember(size, position, mode, maximized))
        })
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn saved_position_preserves_visible_windows_and_keeps_the_title_bar_reachable() {
        use super::{decode_position, keep_visible, Point, Size};
        let window = Size::new(800.0, 600.0);
        let monitor = Size::new(1024.0, 768.0);
        let saved = decode_position("[85,70]").unwrap();
        assert_eq!(keep_visible(saved, window, monitor), saved);
        assert_eq!(
            keep_visible(Point::new(1550.0, 820.0), window, monitor),
            Point::new(904.0, 720.0),
        );
        assert_eq!(
            keep_visible(Point::new(-1500.0, -100.0), window, monitor),
            Point::new(-680.0, 0.0),
        );
        assert_eq!(decode_position("[null,0]"), None);
    }

    #[test]
    fn a_saved_mode_restores_and_a_missing_or_broken_one_is_a_plain_window() {
        assert_eq!(
            serde_json::from_str::<super::Mode>(r#"{"fullscreen":true,"maximized":false}"#).ok(),
            Some(super::Mode {
                fullscreen: true,
                maximized: false,
            })
        );
        assert_eq!(serde_json::from_str::<super::Mode>("[1]").ok(), None);
        assert_eq!(
            super::Mode::default(),
            super::Mode {
                fullscreen: false,
                maximized: false,
            }
        );
    }

    #[test]
    fn saved_size_restores_logical_dimensions_and_ignores_unusable_values() {
        assert_eq!(
            super::decode("[1100,545]"),
            Some(iced::Size::new(1100.0, 545.0))
        );
        for value in [
            "null",
            "[0,545]",
            "[1100,0]",
            "[999999,545]",
            "[1100,1e100]",
        ] {
            assert_eq!(super::decode(value), None);
        }
    }
}
