#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize, serde::Serialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<crate::ffi::GhosttyColorRgb> for Rgb {
    fn from(color: crate::ffi::GhosttyColorRgb) -> Self {
        Rgb {
            r: color.r,
            g: color.g,
            b: color.b,
        }
    }
}

/// libghostty's style flag bits, as `ghostty/vt/style.h` defines them.
pub mod style {
    pub const BOLD: u16 = 1 << 0;
    pub const ITALIC: u16 = 1 << 1;
    pub const FAINT: u16 = 1 << 2;
    pub const BLINK: u16 = 1 << 3;
    pub const INVERSE: u16 = 1 << 4;
    pub const INVISIBLE: u16 = 1 << 5;
    pub const STRIKETHROUGH: u16 = 1 << 6;
    pub const OVERLINE: u16 = 1 << 7;
    pub const UNDERLINE_SHIFT: u16 = 8;
    pub const UNDERLINE_MASK: u16 = 0b111 << UNDERLINE_SHIFT;
}

#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize, serde::Serialize))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// The grapheme cluster, empty for a blank cell or a wide character's tail.
    pub text: String,
    pub fg: Rgb,
    pub bg: Rgb,
    /// Whether the cell sets its own background rather than the default.
    pub has_bg: bool,
    pub flags: u16,
    pub selected: bool,
    /// The left half of a two-column character, whose glyph covers the next cell too.
    pub wide: bool,
}

#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize, serde::Serialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
    HollowBlock,
}

#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize, serde::Serialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub shape: CursorShape,
    pub blinking: bool,
}

/// What a renderer draws: the visible grid, row-major, and which rows
/// changed since the frame before.
#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize, serde::Serialize))]
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub cols: u16,
    pub rows: u16,
    pub cells: Vec<Cell>,
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor_color: Rgb,
    pub cursor: Option<Cursor>,
    pub dirty_rows: Vec<u16>,
}

impl Frame {
    pub fn cell(&self, x: u16, y: u16) -> &Cell {
        &self.cells[usize::from(y) * usize::from(self.cols) + usize::from(x)]
    }

    /// One row's text, trailing blanks trimmed, for tests and accessibility.
    pub fn row_text(&self, y: u16) -> String {
        let start = usize::from(y) * usize::from(self.cols);
        let row = &self.cells[start..start + usize::from(self.cols)];
        let text: String = row
            .iter()
            .enumerate()
            .filter(|&(x, cell)| !(cell.text.is_empty() && x > 0 && row[x - 1].wide))
            .map(|(_, cell)| {
                if cell.text.is_empty() {
                    " "
                } else {
                    &cell.text
                }
            })
            .collect();
        text.trim_end().to_string()
    }
}
