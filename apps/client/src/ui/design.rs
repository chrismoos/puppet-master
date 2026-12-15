use iced::{
    widget::{button, container, text_input},
    Border, Color, Font, Theme,
};
use std::{collections::HashMap, sync::OnceLock};

const CSS: &str = include_str!("../../../../web/src/styles.css");
pub const TOPBAR_HEIGHT: f32 = 46.0;
pub const TAB_HEIGHT: f32 = 32.0;
pub const RAIL_WIDTH: f32 = 58.0;
pub const SIDEBAR_WIDTH: f32 = 304.0;
pub const MONO: Font = Font::with_name("Puppet Master Interface Mono");
pub const SANS: Font = Font::with_name("Puppet Master Interface Sans");
/// The platform's system UI face, which the dashboard's rendered Markdown
/// asks for with `ui-sans-serif, system-ui`. Without a name for it the
/// renderer's generic sans-serif face stands in.
pub fn system_ui() -> Font {
    static FAMILY: OnceLock<Option<&'static str>> = OnceLock::new();
    match *FAMILY.get_or_init(system_ui_family) {
        Some(name) => Font::with_name(name),
        None => Font {
            family: iced::font::Family::SansSerif,
            ..Font::DEFAULT
        },
    }
}

#[cfg(target_os = "macos")]
fn system_ui_family() -> Option<&'static str> {
    Some(".SF NS")
}

#[cfg(target_os = "windows")]
fn system_ui_family() -> Option<&'static str> {
    Some("Segoe UI")
}

/// The family fontconfig gives `system-ui`, as a browser on the same desktop
/// draws it.
#[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
fn system_ui_family() -> Option<&'static str> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", "system-ui"])
        .output()
        .ok()?;
    let family = String::from_utf8(output.stdout).ok()?;
    let family = family.trim();
    (!family.is_empty()).then(|| &*Box::leak(family.to_owned().into_boxed_str()))
}

#[cfg(target_arch = "wasm32")]
fn system_ui_family() -> Option<&'static str> {
    None
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
pub enum UiTheme {
    #[default]
    Midnight,
    Graphite,
    Studio,
}
impl UiTheme {
    pub const ALL: [Self; 3] = [Self::Midnight, Self::Graphite, Self::Studio];
    pub fn name(self) -> &'static str {
        match self {
            Self::Midnight => "standard",
            Self::Graphite => "graphite",
            Self::Studio => "studio",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Graphite => "Graphite",
            Self::Studio => "Studio",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "graphite" | "compact" => Self::Graphite,
            "studio" => Self::Studio,
            _ => Self::Midnight,
        }
    }
}
impl std::fmt::Display for UiTheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
impl Appearance {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}
impl std::fmt::Display for Appearance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Design {
    pub theme: UiTheme,
    pub dark: bool,
}
impl Default for Design {
    fn default() -> Self {
        Self {
            theme: UiTheme::Midnight,
            dark: true,
        }
    }
}
impl Design {
    fn tokens(self) -> &'static HashMap<String, String> {
        static TOKENS: OnceLock<HashMap<UiTheme, HashMap<String, String>>> = OnceLock::new();
        &TOKENS.get_or_init(|| {
            UiTheme::ALL
                .into_iter()
                .map(|theme| (theme, read_tokens(CSS, theme)))
                .collect()
        })[&self.theme]
    }
    pub fn color(self, key: &str) -> Color {
        parse_color(&self.value(key), self.dark).unwrap_or(Color::TRANSPARENT)
    }
    pub fn color_or(self, key: &str, fallback: &str) -> Color {
        parse_color(&self.value(key), self.dark).unwrap_or_else(|| self.color(fallback))
    }
    pub fn value(self, key: &str) -> String {
        let mut value = self.tokens().get(key).cloned().unwrap_or_default();
        for _ in 0..12 {
            let Some(reference) = value.strip_prefix("var(").and_then(|s| s.strip_suffix(')'))
            else {
                break;
            };
            value = self
                .tokens()
                .get(reference.trim_start_matches("--"))
                .cloned()
                .unwrap_or_default();
        }
        value
    }
    pub fn padding(self, key: &str) -> iced::Padding {
        let values: Vec<f32> = self
            .value(key)
            .split_whitespace()
            .filter_map(|s| s.strip_suffix("px").unwrap_or(s).parse().ok())
            .collect();
        let (top, right, bottom, left) = match values.as_slice() {
            [all] => (*all, *all, *all, *all),
            [vertical, horizontal] => (*vertical, *horizontal, *vertical, *horizontal),
            [top, horizontal, bottom] => (*top, *horizontal, *bottom, *horizontal),
            [top, right, bottom, left] => (*top, *right, *bottom, *left),
            _ => (0.0, 0.0, 0.0, 0.0),
        };
        iced::Padding {
            top,
            right,
            bottom,
            left,
        }
    }
    pub fn shadow(self, key: &str) -> iced::Shadow {
        parse_shadow(&self.value(key), self.dark).unwrap_or_default()
    }
    /// A CSS length in `em`, such as a letter-spacing token.
    pub fn em(self, key: &str) -> f32 {
        let value = self.value(key);
        value
            .trim()
            .strip_suffix("em")
            .and_then(|v| v.parse().ok())
            .unwrap_or_default()
    }
    /// The CSS `ch` unit: the advance of `0` in the interface face.
    pub fn ch(self, size: f32) -> f32 {
        const MONO_ZERO_EM: f32 = 0.6;
        const SANS_ZERO_EM: f32 = 0.630_859_4;
        size * if self.theme == UiTheme::Midnight {
            MONO_ZERO_EM
        } else {
            SANS_ZERO_EM
        }
    }
    pub fn weight(self, weight: iced::font::Weight) -> Font {
        Font {
            weight,
            ..self.font()
        }
    }
    pub fn px(self, key: &str) -> f32 {
        self.value(key)
            .trim_end_matches("px")
            .parse()
            .unwrap_or_default()
    }
    pub fn control_padding(self) -> iced::Padding {
        let vertical = ((self.px("control-h") - self.px("base-font-size") * 1.5) / 2.0).max(0.0);
        iced::Padding {
            top: vertical,
            right: 10.0,
            bottom: vertical,
            left: 10.0,
        }
    }
    pub fn button_font(self, primary: bool) -> Font {
        let regular = self.value("btn-weight").parse::<u16>().unwrap_or(400);
        let weight = if primary {
            self.value("btn-primary-weight").parse().unwrap_or(regular)
        } else {
            regular
        };
        Font {
            weight: match weight {
                100 => iced::font::Weight::Thin,
                200 => iced::font::Weight::ExtraLight,
                300 => iced::font::Weight::Light,
                500 => iced::font::Weight::Medium,
                600 => iced::font::Weight::Semibold,
                700 => iced::font::Weight::Bold,
                800 => iced::font::Weight::ExtraBold,
                900 => iced::font::Weight::Black,
                _ => iced::font::Weight::Normal,
            },
            ..self.font()
        }
    }
    pub fn button_label(self, label: String) -> String {
        if self.value("btn-transform") == "uppercase" {
            label.to_uppercase()
        } else {
            label
        }
    }
    pub fn font(self) -> Font {
        if self.theme == UiTheme::Midnight {
            MONO
        } else {
            SANS
        }
    }
    pub fn label(self, text: &str) -> String {
        if self.value("label-transform") == "uppercase" {
            text.to_uppercase()
        } else {
            text.into()
        }
    }
    pub fn theme(self) -> Theme {
        Theme::custom(
            format!(
                "pm.{}.{}",
                self.theme.name(),
                if self.dark { "dark" } else { "light" }
            ),
            iced::theme::Palette {
                background: self.color("bg"),
                text: self.color("text"),
                primary: self.color("blue"),
                success: self.color("green"),
                warning: self.color("amber"),
                danger: self.color("red"),
            },
        )
    }
    pub fn of(theme: &Theme) -> Self {
        let name = theme.to_string();
        let mut parts = name.split('.');
        if parts.next() != Some("pm") {
            return Self::default();
        }
        Self {
            theme: UiTheme::parse(parts.next().unwrap_or_default()),
            dark: parts.next() != Some("light"),
        }
    }
    /// A fill from `key`, or from `fallback` when the theme leaves `key` unset.
    pub fn surface_or(self, key: &str, fallback: &str) -> container::Style {
        container::Style {
            background: Some(self.color_or(key, fallback).into()),
            ..Default::default()
        }
    }
    pub fn surface(self, key: &str) -> container::Style {
        container::Style {
            background: Some(self.color(key).into()),
            text_color: Some(self.color("text")),
            ..Default::default()
        }
    }
    pub fn card(self) -> container::Style {
        container::Style {
            border: Border {
                color: self.color_or("card-line", "line"),
                width: 1.0,
                radius: self.px("radius-card").into(),
            },
            ..self.surface("panel")
        }
    }
}

fn read_tokens(css: &str, theme: UiTheme) -> HashMap<String, String> {
    let mut clean = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        clean.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find("*/") else {
            rest = "";
            break;
        };
        rest = &rest[start + 2 + end + 2..];
    }
    clean.push_str(rest);
    let mut tokens = HashMap::new();
    for block in clean.split('}') {
        let Some((selector, body)) = block.rsplit_once('{') else {
            continue;
        };
        let selector = selector.trim();
        let applies = selector.split(',').any(|s| s.trim() == ":root")
            || selector.contains(&format!("[data-theme=\"{}\"]", theme.name()));
        if !applies {
            continue;
        }
        for declaration in body.split(';') {
            if let Some((key, value)) = declaration.split_once(':') {
                if let Some(key) = key.trim().strip_prefix("--") {
                    tokens.insert(key.into(), value.trim().into());
                }
            }
        }
    }
    tokens
}
/// The branch of a CSS `light-dark(light, dark)` value for the scheme.
fn light_dark(value: &str, dark: bool) -> &str {
    let value = value.trim();
    let Some(pair) = value
        .strip_prefix("light-dark(")
        .and_then(|s| s.strip_suffix(')'))
    else {
        return value;
    };
    let mut depth = 0;
    for (i, ch) in pair.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                return if dark { &pair[i + 1..] } else { &pair[..i] }.trim();
            }
            _ => {}
        }
    }
    value
}

/// Parses the first `x y blur color` of a CSS `box-shadow`. iced's shadow fades
/// over half its radius, so twice the CSS blur matches the browser falloff.
/// CSS `light-dark()` accepts only colors, so a `box-shadow` written as
/// `light-dark(<shadow>, <shadow>)` is invalid and the browser draws none.
pub(super) fn parse_shadow(value: &str, dark: bool) -> Option<iced::Shadow> {
    if value.trim().starts_with("light-dark(") {
        return None;
    }
    let mut tokens = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                tokens.extend(value[start..i].split_whitespace());
                start = value.len();
                break;
            }
            ' ' if depth == 0 => {
                if !value[start..i].trim().is_empty() {
                    tokens.push(value[start..i].trim());
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < value.len() && !value[start..].trim().is_empty() {
        tokens.push(value[start..].trim());
    }
    let mut lengths = Vec::new();
    let mut color = None;
    for token in tokens {
        match token.trim_end_matches("px").parse::<f32>() {
            Ok(length) => lengths.push(length),
            Err(_) => color = color.or_else(|| parse_color(token, dark)),
        }
    }
    let [x, y, blur, ..] = lengths[..] else {
        return None;
    };
    Some(iced::Shadow {
        color: color?,
        offset: iced::Vector::new(x, y),
        blur_radius: blur * 2.0,
    })
}

pub(super) fn parse_color(value: &str, dark: bool) -> Option<Color> {
    let value = light_dark(value, dark);
    if let Some(hex) = value.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        return Some(match hex.len() {
            6 => Color::from_rgb8((n >> 16) as u8, (n >> 8) as u8, n as u8),
            3 => Color::from_rgb8(
                ((n >> 8) & 15) as u8 * 17,
                ((n >> 4) & 15) as u8 * 17,
                (n & 15) as u8 * 17,
            ),
            _ => return None,
        });
    }
    if let Some(values) = value
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let values: Vec<f32> = values
            .split(',')
            .map(|v| v.trim().parse())
            .collect::<Result<_, _>>()
            .ok()?;
        if values.len() == 4 {
            return Some(Color::from_rgba(
                values[0] / 255.0,
                values[1] / 255.0,
                values[2] / 255.0,
                values[3],
            ));
        }
    }
    if value == "transparent" {
        Some(Color::TRANSPARENT)
    } else {
        None
    }
}

pub fn panel(theme: &Theme) -> container::Style {
    Design::of(theme).surface("panel")
}
pub fn background(theme: &Theme) -> container::Style {
    Design::of(theme).surface("bg")
}
pub fn control(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let mut style = button::Style {
        background: Some(d.color("btn-bg").into()),
        text_color: d.color("text"),
        border: Border {
            color: d.color("btn-line"),
            width: 1.0,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    };
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.border.color = d.color("slate");
        style.background = Some(d.color("panel-2").into());
    }
    if status == button::Status::Disabled {
        style.text_color.a *= 0.4;
        style.border.color.a *= 0.4;
        if let Some(iced::Background::Color(color)) = style.background.as_mut() {
            color.a *= 0.4;
        }
    }
    style
}
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let mut style = control(theme, status);
    style.text_color = d.color_or("btn-primary-ink", "blue");
    style.border.color = d.color("blue");
    style.background = Some(d.color_or("btn-primary-bg", "btn-bg").into());
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        let mut hover = d.color("blue");
        if d.value("btn-primary-hover").contains("85%") {
            let bright = d.color("bright");
            hover = Color::from_rgb(
                hover.r * 0.85 + bright.r * 0.15,
                hover.g * 0.85 + bright.g * 0.15,
                hover.b * 0.85 + bright.b * 0.15,
            );
        } else {
            hover.a = 0.12;
        }
        style.background = Some(hover.into());
    }
    if status == button::Status::Disabled {
        style.text_color.a *= 0.4;
        style.border.color.a *= 0.4;
        if let Some(iced::Background::Color(color)) = style.background.as_mut() {
            color.a *= 0.4;
        }
    }
    style
}
pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let mut style = control(theme, status);
    style.text_color = d.color("red");
    style.border.color = d.color("red");
    style.border.color.a *= 0.35;
    style.background = None;
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.border.color = d.color("red");
        let mut tint = d.color("red");
        tint.a *= 0.12;
        style.background = Some(tint.into());
    }
    if status == button::Status::Disabled {
        style.text_color.a *= 0.4;
        style.border.color.a *= 0.4;
    }
    style
}
/// CSS padding inside a border of `border` pixels. An iced container draws its
/// border over its padding, while CSS lays padding out inside the border.
pub fn inside_border(padding: impl Into<iced::Padding>, border: f32) -> iced::Padding {
    let padding = padding.into();
    iced::Padding {
        top: padding.top + border,
        right: padding.right + border,
        bottom: padding.bottom + border,
        left: padding.left + border,
    }
}

/// `color-mix(in srgb, color pct%, transparent)`.
pub fn mix(color: Color, pct: f32) -> Color {
    Color {
        a: color.a * pct / 100.0,
        ..color
    }
}

/// Source-over compositing of `top` onto `bottom`, as CSS paints a border
/// over the background beneath it.
pub fn over(top: Color, bottom: Color) -> Color {
    let a = top.a + bottom.a * (1.0 - top.a);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let channel = |t: f32, b: f32| (t * top.a + b * bottom.a * (1.0 - top.a)) / a;
    Color {
        r: channel(top.r, bottom.r),
        g: channel(top.g, bottom.g),
        b: channel(top.b, bottom.b),
        a,
    }
}

/// `.terminal-tabs-icon`: transparent until hovered, then `--panel-2`. Its
/// transparent CSS border shows the background, so iced draws none.
pub fn tab_icon_button(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| d.color("panel-2").into()),
        border: Border {
            radius: 3.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// `.pane-tab-close`: a red wash and border while hovered.
pub fn tab_close_button(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let red = d.color("red");
    let wash = mix(red, 10.0);
    button::Style {
        background: hovered.then(|| wash.into()),
        border: Border {
            radius: 3.0.into(),
            width: if hovered { 1.0 } else { 0.0 },
            color: over(mix(red, 30.0), wash),
        },
        ..Default::default()
    }
}

/// `.terminal-tabs .pane-tab`: muted, `--text` on hover, `--bright` when active.
pub fn terminal_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let d = Design::of(theme);
        button::Style {
            text_color: d.color(if active {
                "bright"
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                "text"
            } else {
                "muted"
            }),
            ..Default::default()
        }
    }
}

/// `.btn`: the theme's outlined button, `--panel-2` and a slate edge on hover.
pub fn btn(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let disabled = status == button::Status::Disabled;
    let fade = |c: Color| if disabled { mix(c, 40.0) } else { c };
    let background = if hovered {
        d.color("panel-2")
    } else {
        d.color_or("btn-bg", "transparent")
    };
    button::Style {
        background: Some(fade(background).into()),
        text_color: fade(d.color("text")),
        border: Border {
            color: fade(d.color(if hovered { "slate" } else { "btn-line" })),
            width: 1.0,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    }
}

/// `.btn.btn-primary`.
pub fn btn_primary(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let disabled = status == button::Status::Disabled;
    let fade = |c: Color| if disabled { mix(c, 40.0) } else { c };
    let blue = d.color("blue");
    let background = if hovered {
        parse_color(&d.value("btn-primary-hover"), d.dark).unwrap_or_else(|| mix(blue, 12.0))
    } else {
        parse_color(&d.value("btn-primary-bg"), d.dark)
            .unwrap_or_else(|| d.color_or("btn-bg", "transparent"))
    };
    button::Style {
        background: Some(fade(background).into()),
        text_color: fade(parse_color(&d.value("btn-primary-ink"), d.dark).unwrap_or(blue)),
        border: Border {
            color: fade(blue),
            width: 1.0,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    }
}

/// `.terminal-tabs-resume`: the amber recovery button in the tab strip.
pub fn tab_resume(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    let amber = d.color("amber");
    let fade = |c: Color| {
        if status == button::Status::Disabled {
            mix(c, 40.0)
        } else {
            c
        }
    };
    button::Style {
        background: Some(fade(mix(amber, 8.0)).into()),
        text_color: fade(amber),
        border: Border {
            color: fade(amber),
            width: 1.0,
            radius: d.px("radius-btn").into(),
        },
        ..Default::default()
    }
}

/// A borderless text link whose label underlines while hovered.
pub fn link_button(_status: button::Status) -> button::Style {
    button::Style::default()
}

/// `.btn` with its border drawn dashed by the caller.
pub fn btn_dashed(theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        border: Border {
            width: 0.0,
            ..btn(theme, status).border
        },
        ..btn(theme, status)
    }
}

impl Design {
    /// The `.btn` label font: its weight and letter-spacing tokens.
    pub fn btn_font(self) -> Font {
        self.btn_font_weighted("btn-weight")
    }
    pub fn btn_primary_font(self) -> Font {
        if matches!(self.value("btn-primary-weight").trim(), "" | "initial") {
            self.btn_font()
        } else {
            self.btn_font_weighted("btn-primary-weight")
        }
    }
    fn btn_font_weighted(self, key: &str) -> Font {
        let weight = match self.value(key).trim() {
            "500" => iced::font::Weight::Medium,
            "600" => iced::font::Weight::Semibold,
            "700" => iced::font::Weight::Bold,
            _ => iced::font::Weight::Normal,
        };
        self.weight(weight)
    }
    pub fn btn_label(self, label: &str) -> String {
        if self.value("btn-transform") == "uppercase" {
            label.to_uppercase()
        } else {
            self.sentence(label)
        }
    }
    /// `::first-letter { text-transform: var(--initial-transform) }`: the
    /// sentence-case themes raise only an app label's first letter.
    pub fn sentence(self, label: &str) -> String {
        if self.value("initial-transform") != "uppercase" {
            return label.to_owned();
        }
        let mut chars = label.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

pub fn quiet(theme: &Theme, status: button::Status) -> button::Style {
    let d = Design::of(theme);
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| d.color("hover-tint").into()),
        text_color: if status == button::Status::Hovered {
            d.color("bright")
        } else {
            d.color("muted")
        },
        ..Default::default()
    }
}
pub fn select(
    theme: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    let d = Design::of(theme);
    iced::widget::pick_list::Style {
        text_color: d.color("text"),
        placeholder_color: d.color("dim"),
        handle_color: d.color("muted"),
        background: d.color("panel-3").into(),
        border: Border {
            color: d.color(
                if matches!(status, iced::widget::pick_list::Status::Opened { .. }) {
                    "blue"
                } else {
                    "line"
                },
            ),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
    }
}
/// The global `input, select, textarea` rule: the page background, a line
/// border and `--radius-field`.
pub fn field_input(theme: &Theme, _status: text_input::Status) -> text_input::Style {
    let d = Design::of(theme);
    text_input::Style {
        background: d.color("bg").into(),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-field").into(),
        },
        icon: d.color("muted"),
        placeholder: d.color("dim"),
        value: d.color("bright"),
        selection: d.color("blue"),
    }
}
pub fn field_select(
    theme: &Theme,
    _status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    let d = Design::of(theme);
    iced::widget::pick_list::Style {
        text_color: d.color("bright"),
        placeholder_color: d.color("dim"),
        handle_color: d.color("bright"),
        background: d.color("bg").into(),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-field").into(),
        },
    }
}
pub fn field_editor(
    theme: &Theme,
    _status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    let d = Design::of(theme);
    iced::widget::text_editor::Style {
        background: d.color("bg").into(),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-field").into(),
        },
        placeholder: d.color("dim"),
        value: d.color("bright"),
        selection: d.color("blue"),
    }
}
/// The global control's `padding: 6px 8px` inside its 1px border.
pub const FIELD_PADDING: [f32; 2] = [6.0, 8.0];
/// The global control's `line-height: 1.4`.
pub const FIELD_LINE: f32 = 1.4;
/// How much an overlay scrollbar stands out: `Quiet` follows the dashboard's
/// styled thin bars, `Strong` its unstyled native bar on long content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarWeight {
    Quiet,
    Strong,
}

/// The token the thumb paints with, if any, given whether the bar is under the
/// pointer or dragged and whether its content is scrolling.
pub fn scroller_token(
    weight: ScrollbarWeight,
    grabbed: bool,
    active: bool,
) -> Option<&'static str> {
    match (weight, grabbed, active) {
        (_, false, false) => None,
        (ScrollbarWeight::Quiet, _, _) => Some("line"),
        (ScrollbarWeight::Strong, true, _) => Some("text"),
        (ScrollbarWeight::Strong, false, true) => Some("muted"),
    }
}

/// The token the track paints with, which only a strong bar shows, and only
/// while it is under the pointer or dragged.
pub fn rail_token(weight: ScrollbarWeight, grabbed: bool) -> Option<&'static str> {
    (weight == ScrollbarWeight::Strong && grabbed).then_some("panel-2")
}

/// An overlay scrollbar whose thumb shows only while `active` or while the bar is hovered or dragged.
pub fn overlay_scrollbar(
    theme: &Theme,
    status: iced::widget::scrollable::Status,
    active: bool,
) -> iced::widget::scrollable::Style {
    weighted_overlay_scrollbar(theme, status, active, ScrollbarWeight::Quiet)
}

pub fn weighted_overlay_scrollbar(
    theme: &Theme,
    status: iced::widget::scrollable::Status,
    active: bool,
    weight: ScrollbarWeight,
) -> iced::widget::scrollable::Style {
    use iced::widget::scrollable::{Rail, Scroller, Status};
    let d = Design::of(theme);
    let grabbed = matches!(
        status,
        Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } | Status::Hovered {
            is_horizontal_scrollbar_hovered: true,
            ..
        } | Status::Dragged { .. }
    );
    let rail = Rail {
        background: rail_token(weight, grabbed).map(|token| d.color(token).into()),
        border: Border {
            radius: QUIET_SCROLLER_RADIUS.into(),
            ..Default::default()
        },
        scroller: Scroller {
            background: scroller_token(weight, grabbed, active)
                .map_or(Color::TRANSPARENT, |token| d.color(token))
                .into(),
            border: Border {
                radius: QUIET_SCROLLER_RADIUS.into(),
                ..Default::default()
            },
        },
    };
    let mut style = iced::widget::scrollable::default(theme, status);
    style.vertical_rail = rail;
    style.horizontal_rail = rail;
    style
}
const QUIET_SCROLLER_RADIUS: f32 = 4.0;
pub fn menu(theme: &Theme) -> iced::widget::overlay::menu::Style {
    let d = Design::of(theme);
    iced::widget::overlay::menu::Style {
        background: d.color("panel").into(),
        border: Border {
            color: d.color("line"),
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        text_color: d.color("text"),
        selected_text_color: d.color("bright"),
        selected_background: d.color("panel-2").into(),
        shadow: Default::default(),
    }
}
pub fn editor(
    theme: &Theme,
    _status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    let d = Design::of(theme);
    iced::widget::text_editor::Style {
        background: d.color("panel-3").into(),
        border: Border::default(),
        placeholder: d.color("dim"),
        value: d.color("text"),
        selection: d.color("blue"),
    }
}
pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let d = Design::of(theme);
    text_input::Style {
        background: d.color("panel-3").into(),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                d.color("blue")
            } else {
                d.color("line")
            },
            width: 1.0,
            radius: d.px("radius-input").into(),
        },
        icon: d.color("muted"),
        placeholder: d.color("dim"),
        value: d.color("bright"),
        selection: d.color("blue"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_scrollbar_keeps_one_faint_thumb_and_no_track() {
        use ScrollbarWeight::Quiet;
        assert_eq!(scroller_token(Quiet, false, false), None);
        assert_eq!(scroller_token(Quiet, false, true), Some("line"));
        assert_eq!(scroller_token(Quiet, true, false), Some("line"));
        assert_eq!(rail_token(Quiet, true), None);
    }

    #[test]
    fn a_strong_scrollbar_darkens_while_scrolling_and_more_under_the_pointer() {
        use ScrollbarWeight::Strong;
        assert_eq!(scroller_token(Strong, false, false), None);
        assert_eq!(scroller_token(Strong, false, true), Some("muted"));
        assert_eq!(scroller_token(Strong, true, false), Some("text"));
        assert_eq!(scroller_token(Strong, true, true), Some("text"));
        assert_eq!(rail_token(Strong, false), None);
        assert_eq!(rail_token(Strong, true), Some("panel-2"));
    }

    #[test]
    fn a_translucent_border_composites_over_its_background_like_css() {
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        let border = over(mix(red, 30.0), mix(red, 10.0));
        assert!((border.a - 0.37).abs() < 1e-6);
        assert_eq!(border.r, 1.0);
        assert_eq!(
            over(Color::TRANSPARENT, Color::TRANSPARENT),
            Color::TRANSPARENT
        );
    }

    #[test]
    fn a_css_shadow_doubles_its_blur_and_a_light_dark_shadow_is_invalid() {
        let shadow = parse_shadow("0 8px 24px rgba(19, 24, 33, 0.18)", false).unwrap();
        assert_eq!(shadow.offset, iced::Vector::new(0.0, 8.0));
        assert_eq!(shadow.blur_radius, 48.0);
        assert!((shadow.color.a - 0.18).abs() < 1e-6);
        let token = "light-dark(0 8px 24px rgba(19, 24, 33, 0.18), 0 8px 24px rgba(0, 0, 0, 0.45))";
        assert!(parse_shadow(token, false).is_none());
        assert!(parse_shadow("none", false).is_none());
    }

    #[test]
    fn master_tokens_preserve_themes_and_appearance() {
        let midnight = Design::default();
        assert_eq!(midnight.color("bg"), Color::from_rgb8(11, 14, 20));
        assert_eq!(
            Design {
                dark: false,
                ..midnight
            }
            .color("bg"),
            Color::from_rgb8(242, 244, 247)
        );
        let studio = Design {
            theme: UiTheme::Studio,
            dark: true,
        };
        assert_eq!(studio.color("blue"), studio.color("amber"));
        assert_eq!(studio.px("radius-btn"), 999.0);
        assert_eq!(
            studio.padding("page-pad"),
            iced::Padding {
                top: 36.0,
                right: 52.0,
                bottom: 72.0,
                left: 52.0
            }
        );
        let padding = studio.control_padding();
        assert_eq!(
            padding.top + padding.bottom + studio.px("base-font-size") * 1.5,
            studio.px("control-h")
        );
        assert_eq!(
            Design {
                theme: UiTheme::Graphite,
                dark: true
            }
            .color("row-selected-bg"),
            Color::from_rgb8(32, 33, 37)
        );
    }
    #[test]
    fn nested_rgba_pairs_split_at_the_outer_comma() {
        let value = "light-dark(rgba(35, 41, 54, 0.05), rgba(255, 255, 255, 0.025))";
        assert_eq!(
            parse_color(value, true),
            Some(Color::from_rgba(1.0, 1.0, 1.0, 0.025))
        );
    }

    fn ttf_bmp_cmap_contains(font_bytes: &[u8], codepoint: u16) -> bool {
        const TABLE_RECORD_OFFSET: usize = 12;
        const TABLE_RECORD_LEN: usize = 16;
        const CMAP_FORMAT_4: u16 = 4;

        let u16_at =
            |offset: usize| u16::from_be_bytes([font_bytes[offset], font_bytes[offset + 1]]);
        let u32_at = |offset: usize| {
            u32::from_be_bytes([
                font_bytes[offset],
                font_bytes[offset + 1],
                font_bytes[offset + 2],
                font_bytes[offset + 3],
            ])
        };

        let table_count = u16_at(4) as usize;
        let cmap_offset = (0..table_count).find_map(|idx| {
            let record = TABLE_RECORD_OFFSET + idx * TABLE_RECORD_LEN;
            (&font_bytes[record..record + 4] == b"cmap").then(|| u32_at(record + 8) as usize)
        });
        let Some(cmap_offset) = cmap_offset else {
            return false;
        };

        let subtable_count = u16_at(cmap_offset + 2) as usize;
        for idx in 0..subtable_count {
            let rec = cmap_offset + 4 + idx * 8;
            let subtable = cmap_offset + u32_at(rec + 4) as usize;
            if u16_at(subtable) != CMAP_FORMAT_4 {
                continue;
            }
            let seg_count = (u16_at(subtable + 6) / 2) as usize;
            let end_codes = subtable + 14;
            let start_codes = end_codes + seg_count * 2 + 2;
            let id_deltas = start_codes + seg_count * 2;
            let id_range_offsets = id_deltas + seg_count * 2;
            for seg in 0..seg_count {
                let end = u16_at(end_codes + seg * 2);
                let start = u16_at(start_codes + seg * 2);
                if codepoint < start || codepoint > end {
                    continue;
                }
                let range_offset = u16_at(id_range_offsets + seg * 2);
                let glyph_id = if range_offset == 0 {
                    codepoint.wrapping_add(u16_at(id_deltas + seg * 2))
                } else {
                    let pos = id_range_offsets
                        + seg * 2
                        + range_offset as usize
                        + (codepoint - start) as usize * 2;
                    u16_at(pos)
                };
                if glyph_id != 0 {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn bundled_symbol_fallback_covers_ui_glyphs_without_shadowing_ascii() {
        let symbols = include_bytes!("../../fonts/InterfaceSymbols-Regular.ttf");
        let required = [
            '→', '↗', '↩', '↳', '↺', '⇧', '⋮', '⋯', '⌕', '⌘', '⏎', '▴', '▸', '▾', '○', '●', '☐',
            '☑', '✓', '✕', '❯', '＋',
        ];
        for ch in required {
            assert!(
                ttf_bmp_cmap_contains(symbols, ch as u16),
                "InterfaceSymbols-Regular.ttf is missing UI glyph U+{:04X} ({ch})",
                ch as u32
            );
        }
        for ascii in ['+', 'A', '0', ' '] {
            assert!(
                !ttf_bmp_cmap_contains(symbols, ascii as u16),
                "InterfaceSymbols-Regular.ttf must not shadow ASCII {ascii:?}"
            );
        }
    }
}
