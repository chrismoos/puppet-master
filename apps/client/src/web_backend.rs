use crate::geometry::Fit;
pub use crate::slot::{Event, Input, Slot};
use futures::channel::mpsc;
use pm_native_terminal::stream::{Attach, Event as TerminalEvent, Stream};
use pm_protocol::domain::{ClientEnvelope, ClientMsg, Scope, ServerMsg};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use wasm_bindgen::{prelude::*, JsCast};

const MAX_VIEWER: u64 = (1_u64 << 53) - 1;
const INPUT_READY_MS: u32 = 16;
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pmClient)]
    fn setTerminalTextHandler(handler: &js_sys::Function);
    #[wasm_bindgen(js_namespace=pmClient,catch)]
    async fn connectController(
        origin: String,
        username: String,
        password: String,
        setup: bool,
        restore: bool,
        subscribe: Vec<u8>,
        callback: js_sys::Function,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=pmClient)]
    fn disconnectController();
    #[wasm_bindgen(js_namespace=pmClient,catch)]
    async fn decodeTerminalPreview(
        data: Vec<u8>,
        steps: usize,
        theme: JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=pmClient)]
    fn controlCommand(bytes: &[u8]) -> bool;
    #[wasm_bindgen(js_namespace=pmClient,catch)]
    async fn controllerRequest(
        method: String,
        path: String,
        body: String,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=pmClient,catch)]
    async fn terminalUrl(id: f64, generation: f64, viewer: f64) -> Result<JsValue, JsValue>;
}

pub struct Backend {
    pub events: mpsc::UnboundedSender<(u64, Event)>,
    pub epoch: Arc<AtomicU64>,
    pub dirty: Arc<AtomicBool>,
    seq: AtomicU64,
    pending_commands: Arc<Mutex<std::collections::BTreeSet<u64>>>,
}
impl Backend {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<(u64, Event)>) {
        let (events, receiver) = mpsc::unbounded();
        let epoch = Arc::new(AtomicU64::new(0));
        let current_epoch = epoch.clone();
        let output = events.clone();
        let handler = Closure::<dyn FnMut(String, String)>::new(move |owner, text| {
            let _ = output.unbounded_send((
                current_epoch.load(Ordering::Relaxed),
                Event::TerminalText { owner, text },
            ));
        });
        setTerminalTextHandler(&handler.into_js_value().unchecked_into());
        (
            Self {
                events,
                epoch,
                dirty: Arc::new(AtomicBool::new(false)),
                seq: AtomicU64::new(1),
                pending_commands: Arc::new(Mutex::new(Default::default())),
            },
            receiver,
        )
    }
    pub fn connect(
        &mut self,
        origin: String,
        username: String,
        password: String,
        setup: bool,
        restore: bool,
    ) {
        self.disconnect();
        let epoch = self.epoch.load(Ordering::Relaxed);
        let events = self.events.clone();
        let callback_events = events.clone();
        let pending = self.pending_commands.clone();
        let current_epoch = self.epoch.clone();
        let listener =
            Closure::<dyn FnMut(String, JsValue)>::new(move |kind: String, value: JsValue| {
                if current_epoch.load(Ordering::Relaxed) != epoch { return; }
                let event = match kind.as_str() {
                    "connected" => Event::Connected,
                    "setup" => Event::SetupRequired,
                    "account" => {
                        let Some(username) = value.as_string() else { return; };
                        Event::RestoredAccount(username)
                    }
                    "signed-out" => Event::Status(String::new()),
                    "control" => {
                        let bytes = js_sys::Uint8Array::new(&value).to_vec();
                        let Ok(msg) = ServerMsg::decode(&bytes) else {
                            return;
                        };
                        if let ServerMsg::CommandResult {seq,..} = &msg { pending.lock().unwrap().remove(seq); }
                        Event::Control(Arc::new(msg))
                    }
                    _ => {
                        for seq in std::mem::take(&mut *pending.lock().unwrap()) {
                            crate::slot::reject_command(&callback_events, epoch, seq, "Connection closed before this command was confirmed. Check controller state before retrying.");
                        }
                        Event::Status(value.as_string().unwrap_or_else(|| "Connection failed".into()))
                    },
                };
                let _ = callback_events.unbounded_send((epoch, event));
            })
            .into_js_value()
            .unchecked_into();
        wasm_bindgen_futures::spawn_local(async move {
            let bytes = ClientEnvelope {
                seq: 0,
                msg: ClientMsg::Subscribe { scope: Scope::All },
            }
            .encode_to_vec();
            if let Err(error) =
                connectController(origin, username, password, setup, restore, bytes, listener).await
            {
                let _ = events.unbounded_send((
                    epoch,
                    Event::Status(
                        error
                            .as_string()
                            .or_else(|| {
                                error
                                    .dyn_ref::<js_sys::Error>()
                                    .map(|error| error.message().into())
                            })
                            .unwrap_or_else(|| "Could not connect to the controller".into()),
                    ),
                ));
            }
        });
    }
    pub fn disconnect(&mut self) {
        disconnectController();
        self.epoch.fetch_add(1, Ordering::Relaxed);
        self.pending_commands = Arc::new(Mutex::new(Default::default()));
    }
    pub fn slot(&self, id: u64, generation: u64) -> Arc<Slot> {
        let (input, mut receive) = tokio::sync::mpsc::unbounded_channel();
        let slot = Arc::new(Slot {
            id,
            generation,
            viewer: (rand::random::<u64>() & MAX_VIEWER).max(1),
            epoch: self.epoch.load(Ordering::Relaxed),
            fit: Mutex::new(None),
            stream: Mutex::new(None),
            foreground_command: Mutex::new(String::new()),
            revision: AtomicU64::new(0),
            active: AtomicBool::new(true),
            activation: AtomicU64::new(0),
            following: AtomicBool::new(false),
            owned: AtomicBool::new(false),
            held_since_ms: std::sync::atomic::AtomicI64::new(0),
            size_pending_since_ms: std::sync::atomic::AtomicI64::new(0),
            size_pending_grids: std::sync::atomic::AtomicU64::new(0),
            size_matched: AtomicBool::new(false),
            reclaim: AtomicBool::new(true),
            size_prompt_dismissed: AtomicBool::new(false),
            claims: Default::default(),
            fit_activation: AtomicU64::new(0),
            connecting: AtomicBool::new(false),
            connection: AtomicU64::new(0),
            preview_loading: AtomicBool::new(false),
            frame_live: AtomicBool::new(false),
            scrollback_distance: AtomicU64::new(0),
            restore_scroll: AtomicBool::new(false),
            history_failed: Mutex::new(None),
            restore_backfill: Mutex::new(None),
            events: self.events.clone(),
            frame: Mutex::new(None),
            selection: Mutex::new(None),
            input_locked: AtomicBool::new(false),
            focused: AtomicBool::new(false),
            scrollbar_revealed_ms: std::sync::atomic::AtomicI64::new(0),
            link_hint: std::sync::Mutex::new(None),
            cursor_on: AtomicBool::new(true),
            cursor_toggle_ms: std::sync::atomic::AtomicI64::new(0),
            worker_unavailable: AtomicBool::new(false),
            input,
        });
        let weak = Arc::downgrade(&slot);
        wasm_bindgen_futures::spawn_local(async move {
            while let Some(input) = receive.recv().await {
                loop {
                    let Some(slot) = weak.upgrade() else { return };
                    if slot.input_blocked() {
                        break;
                    }
                    let stream = slot.stream.lock().unwrap().clone();
                    if !slot.connecting.load(Ordering::Relaxed) {
                        if let Some(stream) = stream {
                            let screen = stream.screen();
                            let mut vt = screen.lock().unwrap();
                            if let Some(vt) = vt.as_mut() {
                                let (data, submitted) = match &input {
                                    Input::Key(press, submit) => {
                                        vt.clear_selection();
                                        (vt.encode_key(press), *submit)
                                    }
                                    Input::Paste(text) => (vt.encode_paste(text), false),
                                    Input::Text(text) => {
                                        vt.clear_selection();
                                        let _ = vt.scroll(isize::MAX);
                                        (text.as_bytes().to_vec(), false)
                                    }
                                };
                                stream.input(data, submitted);
                                break;
                            }
                        }
                    }
                    drop(slot);
                    gloo_timers::future::TimeoutFuture::new(INPUT_READY_MS).await;
                }
            }
        });
        slot
    }
    pub fn preview(
        &self,
        slot: Arc<Slot>,
        preview: crate::warm::Preview,
        theme: pm_native_terminal::theme::Theme,
    ) {
        let activation = slot.activation.load(Ordering::Relaxed);
        let weak = Arc::downgrade(&slot);
        wasm_bindgen_futures::spawn_local(async move {
            let result = match serde_wasm_bindgen::to_value(&theme) {
                Ok(theme) => {
                    decodeTerminalPreview(preview.data.to_vec(), preview.history.steps, theme).await
                }
                Err(error) => Err(JsValue::from_str(&error.to_string())),
            };
            if let Some(slot) = weak.upgrade() {
                let frame = result
                    .ok()
                    .and_then(|value| serde_wasm_bindgen::from_value(value).ok());
                if slot.finish_preview(activation, frame) {
                    let _ = slot
                        .events
                        .unbounded_send((slot.epoch, Event::PreviewReady(slot.id)));
                }
            }
        });
    }
    pub fn measure(&self, slot: Arc<Slot>, fit: Fit) {
        slot.following.store(false, Ordering::Relaxed);
        if let Some(stream) = slot.stream.lock().unwrap().as_ref() {
            stream.claim(fit.cols, fit.rows);
            return;
        }
        if slot.connecting.swap(true, Ordering::Relaxed) {
            return;
        }
        let connection = slot.connection.fetch_add(1, Ordering::Relaxed) + 1;
        let dirty = self.dirty.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result =
                terminalUrl(slot.id as f64, slot.generation as f64, slot.viewer as f64).await;
            let mut attached = slot.stream.lock().unwrap();
            if slot.connection.load(Ordering::Relaxed) != connection {
                return;
            }
            match result {
                Ok(url) => {
                    let weak = Arc::downgrade(&slot);
                    let current = slot.fit.lock().unwrap().unwrap_or(fit);
                    let stream = Stream::open(
                        slot.id as u32,
                        Attach {
                            url: url.as_string().unwrap_or_default(),
                            generation: slot.generation,
                            viewer: slot.viewer,
                            claim: Some((current.cols, current.rows)),
                            claims: slot.claims.clone(),
                        },
                        move |event| {
                            let Some(slot) = weak.upgrade() else { return };
                            let _attached = slot.stream.lock().unwrap();
                            if slot.connection.load(Ordering::Relaxed) != connection {
                                return;
                            }
                            slot.revision.fetch_add(1, Ordering::Relaxed);
                            if matches!(
                                &event,
                                TerminalEvent::Online | TerminalEvent::Closed { .. }
                            ) {
                                slot.connecting.store(false, Ordering::Relaxed);
                            }
                            if matches!(event, TerminalEvent::Online) {
                                slot.following
                                    .store(!slot.owned.load(Ordering::Relaxed), Ordering::Relaxed);
                            }
                            if let TerminalEvent::Ownership { local, .. } = &event {
                                slot.owned.store(*local, Ordering::Relaxed);
                            }
                            let event = match event {
                                TerminalEvent::Changed => {
                                    if !slot.active.load(Ordering::Relaxed)
                                        || dirty.swap(true, Ordering::Relaxed)
                                    {
                                        return;
                                    }
                                    Event::Dirty
                                }
                                other => Event::Terminal {
                                    terminal: slot.id,
                                    generation: slot.generation,
                                    connection,
                                    event: other,
                                },
                            };
                            let _ = slot.events.unbounded_send((slot.epoch, event));
                        },
                    );
                    *attached = Some(Arc::new(stream));
                }
                Err(error) => {
                    slot.connecting.store(false, Ordering::Relaxed);
                    let _ = slot.events.unbounded_send((
                        slot.epoch,
                        Event::Terminal {
                            terminal: slot.id,
                            generation: slot.generation,
                            connection,
                            event: TerminalEvent::Closed {
                                reason: format!("{error:?}"),
                                code: None,
                            },
                        },
                    ));
                }
            }
        });
    }
    pub fn request(&self, id: u64, method: String, path: String, body: Option<serde_json::Value>) {
        let events = self.events.clone();
        let epoch = self.epoch.load(Ordering::Relaxed);
        wasm_bindgen_futures::spawn_local(async move {
            let result = match controllerRequest(
                method,
                path,
                body.map(|v| v.to_string()).unwrap_or_default(),
            )
            .await
            {
                Ok(value) => serde_wasm_bindgen::from_value(value)
                    .map(Arc::new)
                    .map_err(|e| crate::http_error::Failure::from(e.to_string())),
                Err(error) => {
                    let get = |key: &str| {
                        js_sys::Reflect::get(&error, &wasm_bindgen::JsValue::from_str(key)).ok()
                    };
                    let message = get("message")
                        .and_then(|value| value.as_string())
                        .or_else(|| error.as_string())
                        .unwrap_or_else(|| "Controller request failed".into());
                    let failure = crate::http_error::Failure {
                        message,
                        status: get("status")
                            .and_then(|value| value.as_f64())
                            .and_then(|value| u16::try_from(value as u64).ok()),
                        detail: get("detail")
                            .and_then(|value| serde_wasm_bindgen::from_value(value).ok())
                            .filter(|value: &serde_json::Value| !value.is_null()),
                    };
                    Err(if let Some(status) = failure.status {
                        crate::http_error::Failure::response(
                            status,
                            &serde_json::json!({"error":failure.message,"detail":failure.detail}),
                        )
                    } else {
                        failure
                    })
                }
            };
            let _ = events.unbounded_send((epoch, Event::Api { id, result }));
        });
    }
    pub fn command(&self, msg: ClientMsg) -> u64 {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        if controlCommand(&ClientEnvelope { seq, msg }.encode_to_vec()) {
            self.pending_commands.lock().unwrap().insert(seq);
        } else {
            crate::slot::reject_command(
                &self.events,
                self.epoch.load(Ordering::Relaxed),
                seq,
                "The controller connection is not ready. No command was sent.",
            );
        }
        seq
    }
}
