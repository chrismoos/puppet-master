pub use crate::frame::*;
use crate::{
    input::KeyPress,
    pointer::{
        hyperlink_range, link_in_text, LinkRange, MouseAction, MouseButton, MouseGeometry,
        Scrollbar,
    },
    theme::Theme,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn frame(id: u32) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn terminalAction(id: u32, action: &str, data: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = console)]
    fn warn(message: &str, error: &JsValue);
}

#[derive(serde::Deserialize)]
struct Update {
    cols: u16,
    rows: u16,
    foreground: Rgb,
    background: Rgb,
    cursor_color: Rgb,
    cursor: Option<Cursor>,
    updates: Vec<Row>,
}
#[derive(serde::Deserialize)]
struct Row {
    y: u16,
    continuation: bool,
    wraps: bool,
    cells: Vec<Cell>,
}
#[derive(Debug)]
pub struct Error(String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub struct Vt {
    pub id: u32,
    frame: Frame,
    wrap: Vec<(bool, bool)>,
}
impl Vt {
    pub fn attached(id: u32) -> Self {
        Self {
            id,
            frame: Frame::default(),
            wrap: Vec::new(),
        }
    }
    pub fn update(&mut self) -> Result<&Frame, Error> {
        let value = frame(self.id).map_err(|e| Error(format!("{e:?}")))?;
        if value.is_null() || value.is_undefined() {
            return Err(Error("Terminal is attaching".into()));
        }
        let update: Update =
            serde_wasm_bindgen::from_value(value).map_err(|e| Error(e.to_string()))?;
        self.frame.cols = update.cols;
        self.frame.rows = update.rows;
        self.frame.cells.resize(
            usize::from(update.cols) * usize::from(update.rows),
            Cell::default(),
        );
        self.frame.foreground = update.foreground;
        self.frame.background = update.background;
        self.frame.cursor_color = update.cursor_color;
        self.frame.cursor = update.cursor;
        self.frame.dirty_rows.clear();
        self.wrap.resize(usize::from(update.rows), (false, false));
        for row in update.updates {
            let start = usize::from(row.y) * usize::from(update.cols);
            if row.cells.len() == usize::from(update.cols)
                && start + row.cells.len() <= self.frame.cells.len()
            {
                self.frame.cells[start..start + row.cells.len()].clone_from_slice(&row.cells);
                self.frame.dirty_rows.push(row.y);
                self.wrap[usize::from(row.y)] = (row.continuation, row.wraps);
            }
        }
        Ok(&self.frame)
    }
    /// Runs a terminal action, answering null when it throws. A JavaScript
    /// exception left to unwind through wasm skips Rust's cleanup and leaves
    /// the event loop's state borrowed, which stops the whole client.
    fn action(&self, name: &str, data: JsValue) -> JsValue {
        terminalAction(self.id, name, data).unwrap_or_else(|error| {
            warn(&format!("terminal action {name} failed"), &error);
            JsValue::NULL
        })
    }
    fn numbers(&self, name: &str, values: &[f64]) -> JsValue {
        let a = js_sys::Array::new();
        for value in values {
            a.push(&JsValue::from_f64(*value));
        }
        self.action(name, a.into())
    }
    pub fn clear_selection(&mut self) {
        self.action("clearSelection", JsValue::NULL);
    }
    pub fn selected_text(&mut self) -> String {
        self.action("selectionText", JsValue::NULL)
            .as_string()
            .unwrap_or_default()
    }
    pub fn select_word(&mut self, x: u16, y: u16) -> bool {
        self.numbers("selectWord", &[f64::from(x), f64::from(y)])
            .as_bool()
            .unwrap_or(false)
    }
    pub fn select_line(&mut self, x: u16, y: u16) -> bool {
        self.numbers("selectLine", &[f64::from(x), f64::from(y)])
            .as_bool()
            .unwrap_or(false)
    }
    fn row_wrap(&self, row: u16) -> (bool, bool) {
        self.wrap.get(usize::from(row)).copied().unwrap_or_default()
    }
    fn hyperlink_at(&self, x: u16, y: u16) -> Option<String> {
        self.numbers("hyperlinkAt", &[f64::from(x), f64::from(y)])
            .as_string()
    }
    pub fn link_at(&mut self, x: u16, y: u16) -> Option<String> {
        if x >= self.frame.cols || y >= self.frame.rows {
            return None;
        }
        self.hyperlink_at(x, y).or_else(|| {
            link_in_text(&self.frame, x, y, |row| self.row_wrap(row)).map(|(uri, _)| uri)
        })
    }
    pub fn link_range_at(&mut self, x: u16, y: u16) -> Option<LinkRange> {
        if x >= self.frame.cols || y >= self.frame.rows {
            return None;
        }
        if let Some(uri) = self.hyperlink_at(x, y) {
            return Some(hyperlink_range(
                &self.frame,
                x,
                y,
                |row| self.row_wrap(row),
                |x, y| self.hyperlink_at(x, y).as_deref() == Some(uri.as_str()),
            ));
        }
        link_in_text(&self.frame, x, y, |row| self.row_wrap(row)).map(|(_, range)| range)
    }
    pub fn mouse_tracking(&self) -> bool {
        self.action("isMouseTracking", JsValue::NULL)
            .as_bool()
            .unwrap_or(false)
    }
    pub fn is_alternate_screen(&self) -> bool {
        self.action("isAlternateScreen", JsValue::NULL)
            .as_bool()
            .unwrap_or(false)
    }

    pub fn scrollbar(&self) -> Option<Scrollbar> {
        let a = self.action("scrollbarState", JsValue::NULL);
        if a.is_null() {
            return None;
        }
        let get = |key| {
            js_sys::Reflect::get(&a, &JsValue::from_str(key))
                .ok()?
                .as_f64()
                .map(|x| x as u64)
        };
        Some(Scrollbar {
            total: get("total")?,
            offset: get("offset")?,
            len: get("len")?,
        })
    }
    pub fn screen_point(&self, x: u16, y: u16) -> (u16, u32) {
        let a = self.numbers("screenPoint", &[x as f64, y as f64]);
        let a = js_sys::Array::from(&a);
        (
            a.get(0).as_f64().unwrap_or(x as f64) as u16,
            a.get(1).as_f64().unwrap_or(y as f64) as u32,
        )
    }
    pub fn select_screen(&mut self, from: (u16, u32), to: (u16, u32)) -> bool {
        self.numbers(
            "select",
            &[from.0 as f64, from.1 as f64, to.0 as f64, to.1 as f64],
        );
        true
    }
    pub fn scroll(&mut self, rows: isize) -> Result<(), Error> {
        self.action("scroll", JsValue::from_f64(rows as f64));
        Ok(())
    }
    pub fn encode_key(&mut self, press: &KeyPress) -> Vec<u8> {
        let a = js_sys::Array::new();
        for n in [
            press.key as f64,
            press.mods as f64,
            press.unshifted.map_or(0, u32::from) as f64,
            if press.repeat { 1.0 } else { 0.0 },
        ] {
            a.push(&JsValue::from_f64(n));
        }
        a.push(&JsValue::from_str(&press.text));
        self.action("key", a.into())
            .as_string()
            .unwrap_or_default()
            .into_bytes()
    }
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        self.action("encodePaste", JsValue::from_str(text))
            .as_string()
            .unwrap_or_default()
            .into_bytes()
    }
    pub fn encode_mouse(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        position: (f32, f32),
        mods: u16,
        g: MouseGeometry,
    ) -> Vec<u8> {
        let action = match action {
            MouseAction::Press => 0.0,
            MouseAction::Release => 1.0,
            MouseAction::Motion => 2.0,
        };
        let button = button.map_or(-1.0, |button| f64::from(button.ghostty()));
        js_sys::Uint8Array::new(&self.numbers(
            "mouse",
            &[
                action,
                button,
                position.0 as f64,
                position.1 as f64,
                mods as f64,
                g.width as f64,
                g.height as f64,
                g.cell_width as f64,
                g.cell_height as f64,
                g.padding as f64,
            ],
        ))
        .to_vec()
    }
    pub fn set_theme(&mut self, theme: &Theme) {
        if let Ok(value) = serde_wasm_bindgen::to_value(theme) {
            self.action("setTheme", value);
        }
    }
}
