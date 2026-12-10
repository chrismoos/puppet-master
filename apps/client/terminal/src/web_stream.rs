use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex,
};
static NEXT_STREAM: AtomicU32 = AtomicU32::new(1);
pub use crate::stream_types::{Attach, Event, HistoryCursor};
use crate::{theme::Theme, vt::Vt};
use wasm_bindgen::{prelude::*, JsCast};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn openTerminal(
        id: u32,
        url: &str,
        generation: f64,
        viewer: f64,
        cols: u16,
        rows: u16,
        callback: &js_sys::Function,
    ) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn closeTerminal(id: u32) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn terminalHistory(id: u32) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn appendTerminalHistory(
        id: u32,
        expected: JsValue,
        next: JsValue,
        bytes: &[u8],
    ) -> Result<bool, JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn terminalInput(id: u32, data: &[u8], submit: bool) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = pmClient, catch)]
    fn claimTerminal(id: u32, cols: u16, rows: u16) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = console)]
    fn warn(message: &str, error: &JsValue);
}

/// Logs a failed call into the page instead of letting its exception unwind
/// through wasm, which skips Rust's cleanup and stops the whole client.
fn logged<T: Default>(call: &str, result: Result<T, JsValue>) -> T {
    result.unwrap_or_else(|error| {
        warn(&format!("terminal {call} failed"), &error);
        T::default()
    })
}

pub struct Stream {
    id: u32,
    screen: Arc<Mutex<Option<Vt>>>,
}
impl Stream {
    pub fn open(
        _id: u32,
        attach: Attach,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let id = NEXT_STREAM.fetch_add(1, Ordering::Relaxed);
        let generation = attach.generation;
        let callback =
            Closure::<dyn FnMut(String, JsValue)>::new(move |kind: String, value: JsValue| {
                let cols = js_sys::Reflect::get(&value, &"cols".into())
                    .ok()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default() as u16;
                let rows = js_sys::Reflect::get(&value, &"rows".into())
                    .ok()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default() as u16;
                let event = match kind.as_str() {
                    "changed" => Event::Changed,
                    "replay" => {
                        let Ok(history) =
                            js_sys::Reflect::get(&value, &"history".into()).and_then(|value| {
                                serde_wasm_bindgen::from_value(value)
                                    .map_err(|error| JsValue::from_str(&error.to_string()))
                            })
                        else {
                            return;
                        };
                        let Ok(data) = js_sys::Reflect::get(&value, &"data".into()) else {
                            return;
                        };
                        Event::Replay {
                            generation,
                            history,
                            data: js_sys::Uint8Array::new(&data).to_vec().into(),
                        }
                    }
                    "online" => Event::Online,
                    "size" => Event::PtySize { cols, rows },
                    "owner" => Event::Ownership {
                        local: js_sys::Reflect::get(&value, &"local".into())
                            .ok()
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        cols,
                        rows,
                    },
                    "clipboard" => Event::Clipboard(value.as_string().unwrap_or_default()),
                    "command" => Event::Command(value.as_string().unwrap_or_default()),
                    "closed" => Event::Closed {
                        reason: value
                            .as_string()
                            .unwrap_or_else(|| "Connection closed".into()),
                        code: None,
                    },
                    _ => return,
                };
                on_event(event);
            })
            .into_js_value();
        let (cols, rows) = attach.claim.unwrap_or((0, 0));
        logged(
            "open",
            openTerminal(
                id,
                &attach.url,
                attach.generation as f64,
                attach.viewer as f64,
                cols,
                rows,
                callback.unchecked_ref(),
            ),
        );
        Self {
            id,
            screen: Arc::new(Mutex::new(Some(Vt::attached(id)))),
        }
    }
    pub fn screen(&self) -> Arc<Mutex<Option<Vt>>> {
        self.screen.clone()
    }
    pub fn history(&self) -> Option<HistoryCursor> {
        serde_wasm_bindgen::from_value(logged("history", terminalHistory(self.id))).ok()
    }
    pub fn append_history(
        &self,
        expected: &HistoryCursor,
        next: HistoryCursor,
        bytes: &[u8],
    ) -> Result<bool, String> {
        let expected = serde_wasm_bindgen::to_value(expected).map_err(|e| e.to_string())?;
        let next = serde_wasm_bindgen::to_value(&next).map_err(|e| e.to_string())?;
        appendTerminalHistory(self.id, expected, next, bytes)
            .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))
    }
    pub fn input(&self, data: Vec<u8>, submitted: bool) {
        logged("input", terminalInput(self.id, &data, submitted))
    }
    pub fn claim(&self, cols: u16, rows: u16) {
        logged("claim", claimTerminal(self.id, cols, rows))
    }
    pub fn set_theme(&self, theme: Theme) {
        if let Some(vt) = self.screen.lock().unwrap().as_mut() {
            vt.set_theme(&theme);
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        logged("close", closeTerminal(self.id))
    }
}
