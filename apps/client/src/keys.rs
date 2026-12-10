use iced::keyboard::{self, key::Named, Key};
use pm_native_terminal::input::{keys, mods, KeyPress};

pub fn modifiers(m: keyboard::Modifiers) -> u16 {
    let mut bits = 0;
    if m.shift() {
        bits |= mods::SHIFT
    }
    if m.control() {
        bits |= mods::CTRL
    }
    if m.alt() {
        bits |= mods::ALT
    }
    if m.logo() {
        bits |= mods::SUPER
    }
    bits
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    PageUp,
    PageDown,
    Top,
    Bottom,
}

pub fn history_shortcut(key: &Key, modifiers: keyboard::Modifiers, mac: bool) -> Option<History> {
    if !modifiers.shift() || modifiers.alt() {
        return None;
    }
    match key.as_ref() {
        Key::Named(Named::PageUp) if !modifiers.control() && !modifiers.logo() => {
            Some(History::PageUp)
        }
        Key::Named(Named::PageDown) if !modifiers.control() && !modifiers.logo() => {
            Some(History::PageDown)
        }
        Key::Named(Named::Home) if modifiers.logo() == mac && modifiers.control() != mac => {
            Some(History::Top)
        }
        Key::Named(Named::End) if modifiers.logo() == mac && modifiers.control() != mac => {
            Some(History::Bottom)
        }
        _ => None,
    }
}

pub fn history_platform_is_mac() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let platform = web_sys::window()
            .and_then(|window| window.navigator().platform().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        ["mac", "iphone", "ipad", "ipod"]
            .iter()
            .any(|name| platform.contains(name))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg!(target_os = "macos")
    }
}

impl History {
    pub fn offset(self, bar: pm_native_terminal::pointer::Scrollbar) -> u64 {
        let max = bar.total.saturating_sub(bar.len);
        match self {
            Self::PageUp => bar.offset.saturating_sub(bar.len.max(1)),
            Self::PageDown => bar.offset.saturating_add(bar.len.max(1)).min(max),
            Self::Top => 0,
            Self::Bottom => max,
        }
    }

    pub fn toward_older(self) -> bool {
        matches!(self, Self::PageUp | Self::Top)
    }
}

pub fn sidebar_shortcut(
    key: &Key,
    physical: keyboard::key::Physical,
    modifiers: keyboard::Modifiers,
) -> bool {
    use keyboard::key::{Code, Physical};
    (matches!(key.as_ref(), Key::Character("\\")) || physical == Physical::Code(Code::Backslash))
        && (modifiers.logo() || (modifiers.control() && modifiers.shift()))
}

#[cfg(test)]
mod sidebar_tests {
    use super::*;
    use keyboard::key::{Code, Physical};

    #[test]
    fn a_modifier_pressed_alone_sends_nothing_so_it_keeps_the_selection() {
        let press = |key| keyboard::Event::KeyPressed {
            key,
            modified_key: keyboard::Key::Unidentified,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Left,
            modifiers: keyboard::Modifiers::CTRL,
            text: None,
            repeat: false,
        };
        assert!(encode(&press(keyboard::Key::Named(Named::Control))).is_none());
        assert!(encode(&press(keyboard::Key::Named(Named::Shift))).is_none());
        assert!(encode(&press(keyboard::Key::Character("c".into()))).is_some());
    }

    #[test]
    fn sidebar_shortcut_reserves_shifted_backslash_but_preserves_terminal_quit() {
        let backslash = Physical::Code(Code::Backslash);
        let pipe = Key::Character("|".into());
        assert!(sidebar_shortcut(
            &pipe,
            backslash,
            keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT
        ));
        let slash = Key::Character("\\".into());
        assert!(!sidebar_shortcut(
            &slash,
            backslash,
            keyboard::Modifiers::CTRL
        ));
        assert!(sidebar_shortcut(
            &slash,
            backslash,
            keyboard::Modifiers::LOGO
        ));
    }
}

pub fn encode(event: &keyboard::Event) -> Option<(KeyPress, bool)> {
    let keyboard::Event::KeyPressed {
        key,
        text,
        modifiers: m,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    if matches!(
        key,
        Key::Named(
            Named::Control
                | Named::Shift
                | Named::Alt
                | Named::AltGraph
                | Named::Super
                | Named::Meta
                | Named::Hyper
                | Named::CapsLock
                | Named::NumLock
                | Named::Fn
        )
    ) {
        return None;
    }
    let character = match key {
        Key::Character(s) => s.chars().next(),
        _ => None,
    };
    let code = match key.as_ref() {
        Key::Named(name) => match name {
            Named::Enter => keys::ENTER,
            Named::Tab => keys::TAB,
            Named::Escape => keys::ESCAPE,
            Named::Backspace => keys::BACKSPACE,
            Named::Delete => keys::DELETE,
            Named::ArrowUp => keys::ARROW_UP,
            Named::ArrowDown => keys::ARROW_DOWN,
            Named::ArrowLeft => keys::ARROW_LEFT,
            Named::ArrowRight => keys::ARROW_RIGHT,
            Named::Home => keys::HOME,
            Named::End => keys::END,
            Named::PageUp => keys::PAGE_UP,
            Named::PageDown => keys::PAGE_DOWN,
            Named::Space => keys::SPACE,
            Named::F1 => keys::F1,
            Named::F2 => keys::F2,
            Named::F3 => keys::F3,
            Named::F4 => keys::F4,
            Named::F5 => keys::F5,
            Named::F6 => keys::F6,
            Named::F7 => keys::F7,
            Named::F8 => keys::F8,
            Named::F9 => keys::F9,
            Named::F10 => keys::F10,
            Named::F11 => keys::F11,
            Named::F12 => keys::F12,
            _ => keys::UNIDENTIFIED,
        },
        _ => match character.map(|c| c.to_ascii_lowercase()) {
            Some(c @ 'a'..='z') => [
                keys::A,
                keys::B,
                keys::C,
                keys::D,
                keys::E,
                keys::F,
                keys::G,
                keys::H,
                keys::I,
                keys::J,
                keys::K,
                keys::L,
                keys::M,
                keys::N,
                keys::O,
                keys::P,
                keys::Q,
                keys::R,
                keys::S,
                keys::T,
                keys::U,
                keys::V,
                keys::W,
                keys::X,
                keys::Y,
                keys::Z,
            ][(c as u8 - b'a') as usize],
            Some(c @ '0'..='9') => [
                keys::DIGIT_0,
                keys::DIGIT_1,
                keys::DIGIT_2,
                keys::DIGIT_3,
                keys::DIGIT_4,
                keys::DIGIT_5,
                keys::DIGIT_6,
                keys::DIGIT_7,
                keys::DIGIT_8,
                keys::DIGIT_9,
            ][(c as u8 - b'0') as usize],
            Some(' ') => keys::SPACE,
            Some('-' | '_') => keys::MINUS,
            Some('=' | '+') => keys::EQUAL,
            Some('[' | '{') => keys::BRACKET_LEFT,
            Some(']' | '}') => keys::BRACKET_RIGHT,
            Some('\\' | '|') => keys::BACKSLASH,
            Some(';' | ':') => keys::SEMICOLON,
            Some('\'' | '"') => keys::QUOTE,
            Some(',' | '<') => keys::COMMA,
            Some('.' | '>') => keys::PERIOD,
            Some('/' | '?') => keys::SLASH,
            Some('`' | '~') => keys::BACKQUOTE,
            _ => keys::UNIDENTIFIED,
        },
    };
    Some((
        KeyPress {
            key: code,
            mods: modifiers(*m),
            text: text.as_ref().map(ToString::to_string).unwrap_or_default(),
            unshifted: character.map(|c| c.to_ascii_lowercase()),
            repeat: *repeat,
        },
        matches!(key, Key::Named(Named::Enter)),
    ))
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use keyboard::Modifiers;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn history_offsets_use_the_live_grid_and_ghostty_exposes_alternate_screen() {
        let mut vt = pm_native_terminal::vt::Vt::new(20, 3).unwrap();
        for _ in 0..12 {
            vt.write(b"row\r\n");
        }
        let bar = vt.scrollbar().unwrap();
        assert!(bar.offset >= bar.len);
        assert_eq!(History::PageUp.offset(bar), bar.offset - bar.len);
        assert_eq!(History::PageDown.offset(bar), bar.offset);
        assert_eq!(History::Top.offset(bar), 0);
        assert!(!vt.is_alternate_screen());
        vt.write(b"\x1b[?1049h");
        assert!(vt.is_alternate_screen());
        vt.write(b"\x1b[?1049l");
        assert!(!vt.is_alternate_screen());
    }

    #[test]
    fn history_shortcuts_reserve_only_the_dashboard_modifier_combinations() {
        let shift = Modifiers::SHIFT;
        let ctrl = Modifiers::CTRL;
        let logo = Modifiers::LOGO;
        assert_eq!(
            history_shortcut(&Key::Named(Named::PageUp), shift, false),
            Some(History::PageUp)
        );
        assert_eq!(
            history_shortcut(&Key::Named(Named::PageUp), shift | ctrl, false),
            None
        );
        assert_eq!(
            history_shortcut(&Key::Named(Named::Home), shift | ctrl, false),
            Some(History::Top)
        );
        assert_eq!(
            history_shortcut(&Key::Named(Named::Home), shift | ctrl, true),
            None
        );
        assert_eq!(
            history_shortcut(&Key::Named(Named::End), shift | logo, true),
            Some(History::Bottom)
        );
    }
}
