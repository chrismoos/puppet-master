use crate::geometry::Fit;
use base64::Engine;
use futures::{channel::mpsc, SinkExt, StreamExt};
use pm_native_terminal::stream::{Attach, Event as TerminalEvent, Stream};
use pm_protocol::domain::{ClientEnvelope, ClientMsg, Scope, ServerMsg};
use serde::Deserialize;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const KEEPALIVE: Duration = Duration::from_secs(25);
const ACCESS_TOKEN_MARGIN_MS: u64 = 30_000;
const INPUT_READY_RECHECK: Duration = Duration::from_millis(100);
const RECONNECT_DELAY: Duration = Duration::from_secs(1);
const MAX_VIEWER: u64 = (1_u64 << 53) - 1;
pub use crate::slot::{Event, Input, Slot};

#[derive(Clone)]
pub struct Auth {
    pub origin: url::Url,
    pub client: reqwest::Client,
    token: Arc<tokio::sync::Mutex<Option<Token>>>,
}

impl Auth {
    async fn access_token(&self) -> Result<String, crate::http_error::Failure> {
        let mut cache = self.token.lock().await;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        if cache
            .as_ref()
            .is_none_or(|token| token.expires_at_unix_ms <= now + ACCESS_TOKEN_MARGIN_MS)
        {
            let response = self
                .client
                .post(self.origin.join("api/web/token").unwrap())
                .send()
                .await
                .map_err(|_| "Could not reach the controller")?;
            let status = response.status();
            if !status.is_success() {
                let message = if status == reqwest::StatusCode::UNAUTHORIZED {
                    "Sign in again to reconnect"
                } else {
                    "Could not authenticate with the controller"
                };
                return Err(crate::http_error::Failure::response(
                    status.as_u16(),
                    &serde_json::json!({"error": message}),
                ));
            }
            *cache = Some(
                response
                    .json::<Token>()
                    .await
                    .map_err(|_| "Invalid authentication response")?,
            );
        }
        Ok(cache.as_ref().unwrap().access_token.clone())
    }

    async fn request_detailed(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, crate::http_error::Failure> {
        let url = self.origin.join(path).map_err(|e| e.to_string())?;
        if url.origin() != self.origin.origin() {
            return Err("Controller requests must stay on the connected origin".into());
        }
        let cookie_authenticated =
            method == "POST" && matches!(path, "api/logout" | "api/user/password");
        for attempt in 0..2 {
            let mut request = self.client.request(
                reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?,
                url.clone(),
            );
            if !cookie_authenticated {
                request = request.bearer_auth(self.access_token().await?);
            }
            if let Some(body) = &body {
                request = request.json(body);
            }
            let response = request
                .send()
                .await
                .map_err(|_| "Controller request failed".to_string())?;
            if !cookie_authenticated
                && response.status() == reqwest::StatusCode::UNAUTHORIZED
                && attempt == 0
            {
                self.token.lock().await.take();
                continue;
            }
            let status = response.status();
            let review_render = path
                .split('?')
                .next()
                .is_some_and(|path| path.starts_with("api/reviews/") && path.ends_with("/diff"));
            let review_file = path
                .split('?')
                .next()
                .is_some_and(|path| path.starts_with("api/reviews/") && path.ends_with("/file"));
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            let snapshot = response
                .headers()
                .get("x-review-snapshot")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let live = response
                .headers()
                .get("x-review-live")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let disposition = response
                .headers()
                .get(reqwest::header::CONTENT_DISPOSITION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let bytes = response
                .bytes()
                .await
                .map_err(|_| "Could not read the controller response".to_string())?;
            if status.is_success() && review_file {
                return Ok(
                    serde_json::json!({"bytes": base64::engine::general_purpose::STANDARD.encode(&bytes), "content_type": content_type, "snapshot": snapshot}),
                );
            }
            if status.is_success()
                && method == "GET"
                && path.starts_with("api/connection-calls/")
                && path.ends_with("/arguments")
            {
                let text = String::from_utf8(bytes.to_vec())
                    .map_err(|_| "The controller arguments were not UTF-8".to_owned())?;
                return Ok(serde_json::json!({ "text": text, "disposition": disposition }));
            }
            if status.is_success()
                && content_type.starts_with("text/plain")
                && path.starts_with("api/sessions/")
                && path.ends_with("/output")
            {
                return Ok(serde_json::Value::String(
                    String::from_utf8_lossy(&bytes).into_owned(),
                ));
            }
            let value = if bytes.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                    serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
                })
            };
            if !status.is_success() {
                return Err(crate::http_error::Failure::response(
                    status.as_u16(),
                    &value,
                ));
            }
            return Ok(if review_render {
                serde_json::json!({"text": String::from_utf8_lossy(&bytes), "snapshot": snapshot, "live": live})
            } else {
                value
            });
        }
        Err("Sign in again to reconnect".into())
    }
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        self.request_detailed(method, path, body)
            .await
            .map_err(|error| error.message)
    }
    async fn json(
        &self,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        self.request("POST", path, body).await
    }
    async fn post_bytes(
        &self,
        path: &str,
        body: Vec<u8>,
    ) -> Result<(u16, serde_json::Value), String> {
        let url = self.origin.join(path).map_err(|e| e.to_string())?;
        if url.origin() != self.origin.origin() {
            return Err("Controller requests must stay on the connected origin".into());
        }
        for attempt in 0..2 {
            let response = self
                .client
                .post(url.clone())
                .bearer_auth(self.access_token().await.map_err(|e| e.message)?)
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .body(body.clone())
                .send()
                .await
                .map_err(|_| "Controller request failed".to_string())?;
            if response.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                self.token.lock().await.take();
                continue;
            }
            let status = response.status().as_u16();
            let bytes = response
                .bytes()
                .await
                .map_err(|_| "Could not read the controller response".to_string())?;
            return Ok((
                status,
                serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
            ));
        }
        Err("Sign in again to reconnect".into())
    }
    async fn control_url(&self) -> Result<String, crate::http_error::Failure> {
        let value = self.request_detailed("POST", "api/ws/ticket", None).await?;
        self.socket_url(
            "ws",
            &[(
                "ticket",
                value["ticket"]
                    .as_str()
                    .ok_or("Missing socket ticket")?
                    .to_string(),
            )],
        )
        .map_err(Into::into)
    }
    async fn terminal_url(&self, slot: &Slot) -> Result<String, String> {
        let value = self
            .json(
                &format!("api/terminals/{}/attach-ticket", slot.id),
                Some(serde_json::json!({"generation":slot.generation})),
            )
            .await?;
        self.socket_url(
            &format!("ws/terminal/{}", slot.id),
            &[
                ("generation", slot.generation.to_string()),
                ("viewer", slot.viewer.to_string()),
                ("paged", "true".to_string()),
                (
                    "ghostty",
                    pm_protocol::GHOSTTY_SNAPSHOT_COMPATIBILITY
                        .trim()
                        .to_string(),
                ),
                (
                    "ticket",
                    value["ticket"]
                        .as_str()
                        .ok_or("Missing terminal ticket")?
                        .to_string(),
                ),
            ],
        )
    }
    fn socket_url(&self, path: &str, pairs: &[(&str, String)]) -> Result<String, String> {
        let mut url = self.origin.join(path).map_err(|e| e.to_string())?;
        url.set_scheme(if self.origin.scheme() == "https" {
            "wss"
        } else {
            "ws"
        })
        .map_err(|_| "Invalid socket scheme")?;
        url.query_pairs_mut()
            .extend_pairs(pairs.iter().map(|(k, v)| (*k, v.as_str())));
        Ok(url.into())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    access_token: String,
    expires_at_unix_ms: u64,
}

pub struct Backend {
    pub runtime: tokio::runtime::Runtime,
    pub events: mpsc::UnboundedSender<(u64, Event)>,
    pub epoch: Arc<AtomicU64>,
    pub auth: Arc<Mutex<Option<Auth>>>,
    pub commands: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<ClientEnvelope>>>>,
    pub dirty: Arc<AtomicBool>,
    /// The terminal theme new streams start in, so their first frames are
    /// not drawn in another palette before the theme is applied.
    pub theme: Arc<Mutex<Option<pm_native_terminal::theme::Theme>>>,
    control: Option<tokio::task::JoinHandle<()>>,
    seq: AtomicU64,
}

impl Backend {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<(u64, Event)>) {
        let (events, receiver) = mpsc::unbounded();
        (
            Self {
                runtime: tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("network runtime"),
                events,
                epoch: Arc::new(AtomicU64::new(0)),
                auth: Arc::new(Mutex::new(None)),
                commands: Arc::new(Mutex::new(None)),
                dirty: Arc::new(AtomicBool::new(false)),
                theme: Arc::new(Mutex::new(None)),
                control: None,
                seq: AtomicU64::new(1),
            },
            receiver,
        )
    }
    /// Signs in with the password, or resumes `session` when one is given.
    pub fn connect(
        &mut self,
        origin: String,
        username: String,
        password: String,
        setup: bool,
        session: Option<String>,
    ) {
        if let Some(task) = self.control.take() {
            task.abort();
        }
        let epoch = self.epoch.fetch_add(1, Ordering::Relaxed) + 1;
        self.auth = Arc::new(Mutex::new(None));
        self.commands = Arc::new(Mutex::new(None));
        let events = self.events.clone();
        let auth_store = self.auth.clone();
        let commands = self.commands.clone();
        self.control = Some(self.runtime.spawn(async move {
            let result: Result<(), String> = async {
                let origin = controller_origin(&origin)?;
                let mut headers = reqwest::header::HeaderMap::new();
                headers.insert(reqwest::header::ORIGIN, origin.as_str().trim_end_matches('/').parse().map_err(|_| "Invalid controller origin")?);
                let jar = Arc::new(reqwest::cookie::Jar::default());
                let client = reqwest::Client::builder().cookie_provider(jar.clone()).timeout(CONNECT_TIMEOUT).default_headers(headers).build().map_err(|e|e.to_string())?;
                if let Some(token) = session {
                    jar.add_cookie_str(&crate::ui::session_store::cookie(&token), &origin);
                    let probe = client.post(origin.join("api/web/token").unwrap()).send().await.map_err(|_| "Could not connect. Check the controller address and its TLS certificate.".to_string())?;
                    if matches!(probe.status(), reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN) {
                        let _ = events.unbounded_send((epoch, Event::SessionExpired));
                        return Ok(());
                    }
                    if !probe.status().is_success() {
                        return Err(format!("The controller answered {}", probe.status()));
                    }
                } else {
                let endpoint = if setup { "api/setup" } else { "api/login" };
                let response = client.post(origin.join(endpoint).unwrap()).json(&serde_json::json!({"username":username,"password":password})).send().await.map_err(|_| "Could not connect. Check the controller address and its TLS certificate.".to_string())?;
                if !response.status().is_success() {
                    if !setup && response.status() == reqwest::StatusCode::UNAUTHORIZED {
                        if let Ok(probe) = client.get(origin.join("api/me").unwrap()).send().await {
                            if probe.status() == reqwest::StatusCode::NOT_FOUND
                                && probe.json::<serde_json::Value>().await.is_ok_and(|body| body["setup"] == true)
                            {
                                let _ = events.unbounded_send((epoch, Event::SetupRequired));
                                return Ok(());
                            }
                        }
                    }
                    let fallback = if setup { "The controller refused account setup" } else { "The controller refused the username or password" };
                    return Err(response.json::<serde_json::Value>().await.ok()
                        .and_then(|body| body["error"].as_str().map(str::to_owned))
                        .unwrap_or_else(|| fallback.into()));
                }
                use reqwest::cookie::CookieStore;
                if let Some(token) = jar.cookies(&origin).and_then(|header| crate::ui::session_store::token_from_cookies(header.to_str().ok()?)) {
                    let _ = events.unbounded_send((epoch, Event::Session(token)));
                }
                }
                let auth = Auth { origin, client, token:Arc::new(tokio::sync::Mutex::new(None)) };
                *auth_store.lock().unwrap() = Some(auth.clone());
                loop {
                    let url = match auth.control_url().await {
                        Ok(url) => url,
                        Err(error) if error.status.is_some_and(|status| {
                            let status = reqwest::StatusCode::from_u16(status).unwrap();
                            status.is_client_error()
                                && status != reqwest::StatusCode::REQUEST_TIMEOUT
                                && status != reqwest::StatusCode::TOO_MANY_REQUESTS
                        }) => return Err(error.message),
                        Err(error) => {
                            let _ = events.unbounded_send((epoch, Event::Status(format!("{}. Reconnecting…", error.message))));
                            tokio::time::sleep(RECONNECT_DELAY).await;
                            continue;
                        }
                    };
                    if let Ok((socket, _)) = tokio_tungstenite::connect_async_with_config(url, None, true).await {
                        use tokio_tungstenite::tungstenite::Message as WsMessage;
                        let (mut sink, mut stream) = socket.split();
                        let subscribe = ClientEnvelope { seq:0, msg:ClientMsg::Subscribe {scope:Scope::All} };
                        if sink.send(WsMessage::Binary(subscribe.encode_to_vec().into())).await.is_ok() {
                            let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<ClientEnvelope>();
                            *commands.lock().unwrap() = Some(sender);
                            let mut pending = std::collections::BTreeSet::new();
                            let _ = events.unbounded_send((epoch, Event::Connected));
                            let mut ping = tokio::time::interval(KEEPALIVE);
                            loop {
                                tokio::select! {
                                    message = stream.next() => match message {
                                        Some(Ok(WsMessage::Binary(bytes))) => {
                                            if let Ok(message) = ServerMsg::decode(&bytes) {
                                                if let ServerMsg::CommandResult {seq,..} = &message { pending.remove(seq); }
                                                let _ = events.unbounded_send((epoch, Event::Control(Arc::new(message))));
                                            }
                                        }
                                        Some(Ok(WsMessage::Ping(bytes))) => { let _ = sink.send(WsMessage::Pong(bytes)).await; }
                                        Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                                        Some(Ok(_)) => {}
                                    },
                                    command = receiver.recv() => {
                                        let Some(command) = command else { return Ok(()); };
                                        pending.insert(command.seq);
                                        if sink.send(WsMessage::Binary(command.encode_to_vec().into())).await.is_err() { break; }
                                    },
                                    _ = ping.tick() => {
                                        if sink.send(WsMessage::Ping(Vec::new().into())).await.is_err() { break; }
                                    }
                                }
                            }
                            *commands.lock().unwrap() = None;
                            while let Ok(command) = receiver.try_recv() {
                                crate::slot::reject_command(&events, epoch, command.seq, "Connection closed before this command could be sent.");
                            }
                            for seq in pending {
                                crate::slot::reject_command(&events, epoch, seq, "Connection closed before this command was confirmed. Check controller state before retrying.");
                            }
                        }
                    }
                    let _ = events.unbounded_send((epoch, Event::Status("Connection lost. Reconnecting…".into())));
                    tokio::time::sleep(RECONNECT_DELAY).await;
                }
            }.await;
            *commands.lock().unwrap() = None;
            if let Err(error) = result { let _ = events.unbounded_send((epoch, Event::Status(error))); }
        }));
    }
    pub fn disconnect(&mut self) {
        if let Some(task) = self.control.take() {
            task.abort();
        }
        self.epoch.fetch_add(1, Ordering::Relaxed);
        self.auth = Arc::new(Mutex::new(None));
        self.commands = Arc::new(Mutex::new(None));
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
            ready: Arc::new(tokio::sync::Notify::new()),
        });
        let weak = Arc::downgrade(&slot);
        let dirty = self.dirty.clone();
        self.runtime.spawn(async move{while let Some(input)=receive.recv().await{
            loop{
                let Some(slot)=weak.upgrade()else{return};
                if slot.input_blocked() { break; }
                let stream=slot.stream.lock().unwrap().clone();let ready=slot.ready.clone();drop(slot);
                if let Some(stream)=stream{
                    let command=input.clone();
                    let input_slot=weak.clone();
                    let sent=tokio::task::spawn_blocking(move||{
                        let screen=stream.screen();let mut screen=screen.lock().unwrap();let Some(vt)=screen.as_mut()else{return false};
                        let (data,submit)=match command{Input::Key(press,submit)=>{vt.clear_selection();(vt.encode_key(&press),submit)},Input::Paste(text)=>(vt.encode_paste(&text),false),Input::Text(text)=>{vt.clear_selection();let _=vt.scroll(isize::MAX);(text.into_bytes(),false)}};
                        drop(screen);
                        if input_slot.upgrade().is_some_and(|slot| !slot.input_blocked()) { stream.input(data,submit); }
                        true
                    }).await.unwrap_or(false);
                    if sent{if let Some(slot)=weak.upgrade(){slot.revision.fetch_add(1,Ordering::Relaxed);if !dirty.swap(true,Ordering::Relaxed){let _=slot.events.unbounded_send((slot.epoch,Event::Dirty));}}break;}
                }
                tokio::select!{_=ready.notified()=>{},_=tokio::time::sleep(INPUT_READY_RECHECK)=>{}}
            }
        }});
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
        self.runtime.spawn_blocking(move || {
            let frame =
                pm_native_terminal::vt::Vt::restore_paged(&preview.data, preview.history.steps)
                    .and_then(|mut vt| {
                        vt.set_theme(&theme);
                        vt.update().cloned()
                    });
            if let Some(slot) = weak.upgrade() {
                if slot.finish_preview(activation, frame.ok()) {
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
        let Some(auth) = self.auth.lock().unwrap().clone() else {
            slot.connecting.store(false, Ordering::Relaxed);
            return;
        };
        let events = self.events.clone();
        let theme = self.theme.clone();
        let connection = slot.connection.fetch_add(1, Ordering::Relaxed) + 1;
        let dirty = self.dirty.clone();
        let runtime = self.runtime.handle().clone();
        self.runtime.spawn(async move {
            let result = auth.terminal_url(&slot).await;
            let mut attached = slot.stream.lock().unwrap();
            if slot.connection.load(Ordering::Relaxed) != connection {
                return;
            }
            match result {
                Ok(url) => {
                    let slot_events = Arc::downgrade(&slot);
                    let sender = events.clone();
                    let current_fit = slot.fit.lock().unwrap().unwrap_or(fit);
                    let stream = Stream::open_on_atomic(
                        &runtime,
                        Attach {
                            url,
                            generation: slot.generation,
                            viewer: slot.viewer,
                            claim: Some((current_fit.cols, current_fit.rows)),
                            claims: slot.claims.clone(),
                        },
                        move |event| {
                            let Some(slot_events) = slot_events.upgrade() else {
                                return;
                            };
                            let _attached = slot_events.stream.lock().unwrap();
                            if slot_events.connection.load(Ordering::Relaxed) != connection {
                                return;
                            }
                            slot_events.revision.fetch_add(1, Ordering::Relaxed);
                            match event {
                                TerminalEvent::Changed => {
                                    if slot_events.active.load(Ordering::Relaxed)
                                        && !dirty.swap(true, Ordering::Relaxed)
                                    {
                                        let _ = sender
                                            .unbounded_send((slot_events.epoch, Event::Dirty));
                                    }
                                }
                                other => {
                                    if let TerminalEvent::Ownership { local, .. } = &other {
                                        slot_events.owned.store(*local, Ordering::Relaxed);
                                    }
                                    if matches!(other, TerminalEvent::Online) {
                                        slot_events.following.store(
                                            !slot_events.owned.load(Ordering::Relaxed),
                                            Ordering::Relaxed,
                                        );
                                        slot_events.ready.notify_one();
                                    }
                                    let _ = sender.unbounded_send((
                                        slot_events.epoch,
                                        Event::Terminal {
                                            terminal: slot_events.id,
                                            generation: slot_events.generation,
                                            connection,
                                            event: other,
                                        },
                                    ));
                                }
                            }
                        },
                    );
                    stream.set_theme(theme.lock().unwrap().clone().unwrap_or_else(|| {
                        pm_native_terminal::theme::Theme {
                            foreground: pm_native_terminal::vt::Rgb {
                                r: 232,
                                g: 235,
                                b: 241,
                            },
                            background: pm_native_terminal::vt::Rgb {
                                r: 21,
                                g: 23,
                                b: 28,
                            },
                            cursor: pm_native_terminal::vt::Rgb {
                                r: 129,
                                g: 213,
                                b: 185,
                            },
                            palette: Vec::new(),
                        }
                    }));
                    let stream = Arc::new(stream);
                    *attached = Some(stream.clone());
                    let latest = *slot.fit.lock().unwrap();
                    if let Some(latest) = latest.filter(|latest| !latest.same_grid(&current_fit)) {
                        stream.claim(latest.cols, latest.rows);
                    }
                    slot.ready.notify_one();
                }
                Err(error) => {
                    let _ = events.unbounded_send((
                        slot.epoch,
                        Event::Terminal {
                            terminal: slot.id,
                            generation: slot.generation,
                            connection,
                            event: TerminalEvent::Closed {
                                reason: error,
                                code: None,
                            },
                        },
                    ));
                }
            }
            slot.connecting.store(false, Ordering::Relaxed);
        });
    }
    pub fn request(&self, id: u64, method: String, path: String, body: Option<serde_json::Value>) {
        let Some(auth) = self.auth.lock().unwrap().clone() else {
            return;
        };
        let events = self.events.clone();
        let epoch = self.epoch.load(Ordering::Relaxed);
        self.runtime.spawn(async move {
            let result = auth
                .request_detailed(&method, &path, body)
                .await
                .map(Arc::new);
            let _ = events.unbounded_send((epoch, Event::Api { id, result }));
        });
    }
    /// Posts the bytes `body` produces, off the UI thread, to a controller
    /// path and hands back the status with the JSON reply, so a caller can
    /// word its own refusals.
    pub fn post_bytes(
        &self,
        path: String,
        body: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<(u16, serde_json::Value), String>> + 'static {
        let request = self.auth.lock().unwrap().clone().map(|auth| {
            self.runtime.spawn(async move {
                let body = tokio::task::spawn_blocking(body)
                    .await
                    .map_err(|e| e.to_string())??;
                auth.post_bytes(&path, body).await
            })
        });
        async move {
            match request {
                Some(request) => request.await.map_err(|e| e.to_string())?,
                None => Err("The controller connection is not ready.".into()),
            }
        }
    }
    pub fn command(&self, msg: ClientMsg) -> u64 {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let sent = self
            .commands
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|sender| sender.send(ClientEnvelope { seq, msg }).is_ok());
        if !sent {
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

pub fn controller_origin(input: &str) -> Result<url::Url, String> {
    let mut url =
        url::Url::parse(input.trim()).map_err(|_| "Enter a complete controller URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return Err(
            "Use the controller's HTTP or HTTPS origin without a path or credentials".into(),
        );
    }
    url.set_path("/");
    Ok(url)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn authenticated_downloads_preserve_bytes_and_http_refusals() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let payloads = [
            b"{\"markdown\":true}".to_vec(),
            vec![0, 255, 128, 10],
            b"{\"error\":\"Missing file\"}".to_vec(),
            "{\n  \"text\": \"café\", \"value\": 1.00\n}\n"
                .as_bytes()
                .to_vec(),
            b"{\"error\":\"Arguments unavailable\"}".to_vec(),
        ];
        let expected = payloads.clone();
        let server = std::thread::spawn(move || {
            for (index, body) in payloads.into_iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                assert!(String::from_utf8_lossy(&request)
                    .contains("authorization: Bearer fixture-token"));
                let status = if index == 2 || index == 4 {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nx-review-snapshot: 42\r\nContent-Disposition: attachment; filename=\"connection-call-fixture-arguments.json\"\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        let auth = super::Auth {
            origin: format!("http://{address}/").parse().unwrap(),
            client: reqwest::Client::new(),
            token: std::sync::Arc::new(tokio::sync::Mutex::new(Some(super::Token {
                access_token: "fixture-token".into(),
                expires_at_unix_ms: u64::MAX,
            }))),
        };
        for bytes in &expected[..2] {
            let value = auth
                .request_detailed("GET", "api/reviews/2/file?file=README.md", None)
                .await
                .unwrap();
            assert_eq!(
                value["bytes"],
                base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
            );
            assert_eq!(value["snapshot"], 42);
            assert_eq!(value["content_type"], "application/octet-stream");
        }
        let failure = auth
            .request_detailed("GET", "api/reviews/2/file?file=missing", None)
            .await
            .unwrap_err();
        assert_eq!(failure.status, Some(404));
        assert_eq!(failure.message, "Missing file");
        let download = auth
            .request_detailed("GET", "api/connection-calls/fixture/arguments", None)
            .await
            .unwrap();
        assert_eq!(download["text"].as_str().unwrap().as_bytes(), expected[3]);
        assert_eq!(
            download["disposition"],
            "attachment; filename=\"connection-call-fixture-arguments.json\""
        );
        let failure = auth
            .request_detailed("GET", "api/connection-calls/missing/arguments", None)
            .await
            .unwrap_err();
        assert_eq!(failure.status, Some(404));
        assert_eq!(failure.message, "Arguments unavailable");
        server.join().unwrap();
    }
    #[tokio::test]
    async fn account_actions_use_the_session_cookie_without_minting_a_token() {
        use std::io::{BufRead, BufReader, Write};
        use std::sync::Arc;

        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let cookies = Arc::new(reqwest::cookie::Jar::default());
        cookies.add_cookie_str("pm_session=fixture; HttpOnly; Path=/", &origin);
        let auth = super::Auth {
            origin,
            client: reqwest::Client::builder()
                .cookie_provider(cookies)
                .build()
                .unwrap(),
            token: Default::default(),
        };
        let paths = ["api/user/password", "api/logout"];
        let server = std::thread::spawn(move || {
            for path in paths {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    request.push_str(&line);
                }
                assert!(request.starts_with(&format!("POST /{path} ")));
                assert!(request.contains("cookie: pm_session=fixture"));
                assert!(!request.contains("authorization:"));
                reader
                    .get_mut()
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
        });

        for path in paths {
            assert!(auth
                .request_detailed("POST", path, None)
                .await
                .unwrap()
                .is_null());
        }
        server.join().unwrap();
        assert!(auth.token.lock().await.is_none());
    }

    #[test]
    fn control_retries_when_ticket_service_is_temporarily_unavailable() {
        use futures::StreamExt;

        let (mut backend, mut events) = super::Backend::new();
        let listener = backend
            .runtime
            .block_on(async { tokio::net::TcpListener::bind(("127.0.0.1", 0)).await })
            .unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let fixture = backend.runtime.spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as AsyncReader};
            for (path, status, body) in [
                ("api/login", "200 OK", "{}"),
                (
                    "api/web/token",
                    "200 OK",
                    r#"{"accessToken":"fixture","expiresAtUnixMs":18446744073709551615}"#,
                ),
                ("api/ws/ticket", "503 Service Unavailable", "{}"),
                ("api/ws/ticket", "200 OK", r#"{"ticket":"fixture"}"#),
            ] {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = AsyncReader::new(stream);
                let mut request = String::new();
                reader.read_line(&mut request).await.unwrap();
                assert!(request.starts_with(&format!("POST /{path} ")), "{request}");
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).await.unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                reader
                    .get_mut()
                    .write_all(response.as_bytes())
                    .await
                    .unwrap();
            }
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            assert!(socket.next().await.unwrap().unwrap().is_binary());
        });
        backend.connect(origin, "fixture".into(), "fixture".into(), false, None);
        backend.runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let (_, status) = events.next().await.unwrap();
                assert!(matches!(status, super::Event::Status(message) if message.contains("Reconnecting")));
                let (_, connected) = events.next().await.unwrap();
                assert!(matches!(connected, super::Event::Connected));
                fixture.await.unwrap();
            }).await.unwrap();
        });
    }

    /// Answers one HTTP request and returns its request line and headers.
    async fn answer_once(
        listener: &tokio::net::TcpListener,
        status: &str,
        headers: &str,
        body: &str,
    ) -> String {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as AsyncReader};
        let (stream, _) = listener.accept().await.unwrap();
        let mut reader = AsyncReader::new(stream);
        let mut request = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            request.push_str(&line);
        }
        let response = format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        reader
            .get_mut()
            .write_all(response.as_bytes())
            .await
            .unwrap();
        request
    }

    #[test]
    fn a_password_login_hands_back_its_session_cookie() {
        use futures::StreamExt;
        let (mut backend, mut events) = super::Backend::new();
        let listener = backend
            .runtime
            .block_on(async { tokio::net::TcpListener::bind(("127.0.0.1", 0)).await })
            .unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let fixture = backend.runtime.spawn(async move {
            let request = answer_once(
                &listener,
                "200 OK",
                "Set-Cookie: pm_session=stored-token; Path=/; HttpOnly\r\n",
                "{}",
            )
            .await;
            assert!(request.starts_with("POST /api/login "), "{request}");
        });
        backend.connect(origin, "fixture".into(), "fixture".into(), false, None);
        backend.runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let (_, event) = events.next().await.unwrap();
                assert!(matches!(event, super::Event::Session(token) if token == "stored-token"));
                fixture.await.unwrap();
            })
            .await
            .unwrap();
        });
    }

    #[test]
    fn a_stored_session_skips_the_password_and_reports_when_it_has_expired() {
        use futures::StreamExt;
        let (mut backend, mut events) = super::Backend::new();
        let listener = backend
            .runtime
            .block_on(async { tokio::net::TcpListener::bind(("127.0.0.1", 0)).await })
            .unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let fixture = backend.runtime.spawn(async move {
            let request = answer_once(&listener, "401 Unauthorized", "", "{}").await;
            assert!(request.starts_with("POST /api/web/token "), "{request}");
            assert!(
                request.contains("cookie: pm_session=stored-token"),
                "{request}"
            );
        });
        backend.connect(
            origin,
            "fixture".into(),
            String::new(),
            false,
            Some("stored-token".into()),
        );
        backend.runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let (_, event) = events.next().await.unwrap();
                assert!(matches!(event, super::Event::SessionExpired));
                fixture.await.unwrap();
            })
            .await
            .unwrap();
        });
    }

    #[test]
    fn disconnected_commands_fail_instead_of_waiting_for_a_future_connection() {
        let (backend, mut events) = super::Backend::new();
        let seq = backend.command(super::ClientMsg::Subscribe {
            scope: super::Scope::All,
        });
        let (_, event) = events.try_recv().unwrap();
        match event {
            super::Event::Control(message) => match message.as_ref() {
                super::ServerMsg::CommandResult {
                    seq: returned,
                    result,
                    data,
                } => {
                    assert_eq!(*returned, seq);
                    assert!(result.as_ref().unwrap_err().contains("No command was sent"));
                    assert!(data.is_empty());
                }
                _ => panic!("expected a command failure"),
            },
            _ => panic!("expected a control response"),
        }
    }
}
