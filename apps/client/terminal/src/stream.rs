//! One terminal's socket to the controller, feeding its screen.
//!
//! The page that owns the terminal mints the socket's one-use ticket and
//! hands over the whole URL, so the app needs no login of its own.

use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::protocol::{self, Incoming, Replay, FLAG_REPLAY};
use crate::theme::Theme;
use crate::vt::Vt;

pub use crate::stream_types::{Attach, Event, HistoryCursor};

const KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(25);

enum Command {
    Input(Vec<u8>, bool),
    Claim { cols: u16, rows: u16 },
    Resync,
}

/// A running socket. Dropping it closes the socket.
pub struct Stream {
    commands: mpsc::UnboundedSender<Command>,
    screen: Arc<Mutex<Option<Vt>>>,
    theme: Arc<Mutex<Option<Theme>>>,
    task: tokio::task::JoinHandle<()>,
    history: Arc<Mutex<Option<HistoryCursor>>>,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Stream {
    /// Opens the socket on the current tokio runtime. `on_event` is called
    /// from the socket's task, so it should only signal, never block.
    pub fn open(attach: Attach, on_event: impl Fn(Event) + Send + Sync + 'static) -> Stream {
        Self::open_on(&tokio::runtime::Handle::current(), attach, on_event)
    }

    /// Opens the socket on `runtime`, for a caller outside any runtime.
    pub fn open_on(
        runtime: &tokio::runtime::Handle,
        attach: Attach,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Stream {
        Self::open_with_policy(runtime, attach, on_event, false)
    }

    /// Holds the displayed grid until a settled snapshot replaces it after a resize.
    pub fn open_on_atomic(
        runtime: &tokio::runtime::Handle,
        attach: Attach,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Stream {
        Self::open_with_policy(runtime, attach, on_event, true)
    }

    fn open_with_policy(
        runtime: &tokio::runtime::Handle,
        attach: Attach,
        on_event: impl Fn(Event) + Send + Sync + 'static,
        atomic: bool,
    ) -> Stream {
        let (commands, receiver) = mpsc::unbounded_channel();
        let screen = Arc::new(Mutex::new(None));
        let theme = Arc::new(Mutex::new(None));
        let history = Arc::new(Mutex::new(None));
        let on_event: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(on_event);
        let task = runtime.spawn(run(
            attach,
            screen.clone(),
            theme.clone(),
            receiver,
            on_event.clone(),
            history.clone(),
            atomic,
        ));
        Stream {
            commands,
            screen,
            theme,
            task,
            history,
            on_event,
        }
    }

    /// Draws with `theme`'s default colors, now and on every screen a replay brings.
    pub fn set_theme(&self, theme: Theme) {
        if let Some(vt) = self.screen.lock().unwrap().as_mut() {
            vt.set_theme(&theme);
        }
        *self.theme.lock().unwrap() = Some(theme);
    }

    /// The screen, once the first replay has arrived.
    pub fn screen(&self) -> Arc<Mutex<Option<Vt>>> {
        self.screen.clone()
    }

    pub fn history(&self) -> Option<HistoryCursor> {
        self.history.lock().unwrap().clone()
    }

    /// Rejects pages that raced with a replacement replay or another history request.
    pub fn append_history(
        &self,
        expected: &HistoryCursor,
        next: HistoryCursor,
        bytes: &[u8],
    ) -> Result<bool, String> {
        let mut history = self.history.lock().unwrap();
        if history.as_ref() != Some(expected) {
            return Ok(false);
        }
        if !next.follows(expected) {
            return Err("History page does not follow the current cursor".into());
        }
        let mut screen = self.screen.lock().unwrap();
        let Some(vt) = screen.as_mut() else {
            return Ok(false);
        };
        if let Err(error) = vt.append_history(bytes, next.steps) {
            *history = None;
            return Err(error.to_string());
        }
        *history = Some(next);
        drop(screen);
        drop(history);
        (self.on_event)(Event::Changed);
        Ok(true)
    }

    /// Sends typed or pasted bytes. `submitted` marks input ending in Enter.
    pub fn input(&self, data: Vec<u8>, submitted: bool) {
        let _ = self.commands.send(Command::Input(data, submitted));
    }

    /// Claims the terminal's size for this viewer.
    pub fn claim(&self, cols: u16, rows: u16) {
        let _ = self.commands.send(Command::Claim { cols, rows });
    }

    /// Asks for a fresh snapshot, such as after the screen was resized here.
    pub fn resync(&self) {
        let _ = self.commands.send(Command::Resync);
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn run(
    attach: Attach,
    screen: Arc<Mutex<Option<Vt>>>,
    theme: Arc<Mutex<Option<Theme>>>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
    history: Arc<Mutex<Option<HistoryCursor>>>,
    atomic: bool,
) {
    let (reason, code) = match session(
        &attach,
        &screen,
        &theme,
        &mut commands,
        &*on_event,
        &history,
        atomic,
    )
    .await
    {
        Ok(Some((code, reason))) if !reason.is_empty() => (reason, Some(code)),
        Ok(Some((code, _))) => (format!("connection closed ({code})"), Some(code)),
        Ok(None) => ("the controller closed the terminal".to_string(), None),
        Err(error) => (error, None),
    };
    on_event(Event::Closed { reason, code });
}

async fn session(
    attach: &Attach,
    screen: &Mutex<Option<Vt>>,
    theme: &Mutex<Option<Theme>>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    on_event: &(dyn Fn(Event) + Send + Sync),
    history: &Mutex<Option<HistoryCursor>>,
    atomic: bool,
) -> Result<Option<(u16, String)>, String> {
    let url = match attach.claim {
        Some((cols, rows)) => format!(
            "{}&cols={cols}&rows={rows}&claim={}",
            attach.url,
            next_claim(&attach.claims)
        ),
        None => attach.url.clone(),
    };
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|error| error.to_string())?;
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(protocol::SUBPROTOCOL),
    );
    let (socket, _) = tokio_tungstenite::connect_async_with_config(request, None, true)
        .await
        .map_err(|error| format!("could not open the terminal: {error}"))?;
    let (mut writer, mut reader) = socket.split();
    let generation = attach.generation;
    let mut decoding = Decoding {
        atomic,
        ..Decoding::default()
    };
    let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
    loop {
        tokio::select! {
            _ = keepalive.tick() => {
                writer.send(Message::Ping(Vec::new().into())).await.map_err(|error| error.to_string())?;
            }
            message = reader.next() => {
                let Some(message) = message else { return Ok(None) };
                let message = message.map_err(|error| format!("the terminal connection failed: {error}"))?;
                if let Message::Text(text) = &message {
                    if let Ok(control) = serde_json::from_str::<serde_json::Value>(text) {
                        if control["type"] == "terminal-history" {
                            decoding.pending_history = Some(serde_json::from_value(control["history"].clone())
                                .map_err(|_| "Invalid terminal history metadata".to_string())?);
                        }
                    }
                }
                let Message::Binary(frame) = message else {
                    if let Message::Close(frame) = message {
                        return Ok(frame.map(|frame| (u16::from(frame.code), frame.reason.to_string())));
                    }
                    continue;
                };
                let parsed = handle(generation, attach.viewer, &frame, screen, theme, &mut decoding, on_event, history)?;
                if std::mem::take(&mut decoding.resync_requested) {
                    *history.lock().unwrap() = None;
                    writer.send(Message::Binary(protocol::resync(generation).into())).await.map_err(|error| error.to_string())?;
                }
                if parsed > 0 {
                    writer
                        .send(Message::Binary(protocol::ack(generation, parsed).into()))
                        .await
                        .map_err(|error| error.to_string())?;
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { return Ok(None) };
                let frame = match command {
                    Command::Input(data, submitted) => protocol::input(generation, &data, submitted),
                    Command::Claim { cols, rows } => {
                        let request_id = next_claim(&attach.claims);
                        if decoding.atomic {
                            let grid = screen.lock().unwrap().as_mut().and_then(|vt| vt.update().ok()).map(|frame| (frame.cols,frame.rows));
                            if decoding.pending.is_some() || grid != Some((cols,rows)) {
                                decoding.pending = Some(Pending { grid: (cols,rows), claim: Some(request_id) });
                                decoding.resync_requested = true;
                            }
                        }
                        protocol::resize_request(generation, request_id, cols, rows)
                    }
                    Command::Resync => protocol::resync(generation),
                };
                writer.send(Message::Binary(frame.into())).await.map_err(|error| error.to_string())?;
                if std::mem::take(&mut decoding.resync_requested) {
                    *history.lock().unwrap() = None;
                    writer.send(Message::Binary(protocol::resync(generation).into())).await.map_err(|error| error.to_string())?;
                }
            }
        }
    }
}

fn next_claim(claims: &std::sync::atomic::AtomicU64) -> u64 {
    claims.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

struct Pending {
    grid: (u16, u16),
    claim: Option<u64>,
}
#[derive(Default)]
struct Decoding {
    atomic: bool,
    pending: Option<Pending>,
    resync_requested: bool,
    replay: Replay,
    pending_history: Option<HistoryCursor>,
    osc: crate::osc::OscWatch,
    /// The PTY's size from the latest resize frame, which can arrive before the replay it applies to.
    pty: Option<(u16, u16)>,
}

fn handle(
    generation: u64,
    viewer: u64,
    frame: &[u8],
    screen: &Mutex<Option<Vt>>,
    theme: &Mutex<Option<Theme>>,
    decoding: &mut Decoding,
    on_event: &(dyn Fn(Event) + Send + Sync),
    history: &Mutex<Option<HistoryCursor>>,
) -> Result<u32, String> {
    match protocol::decode(frame) {
        Some(Incoming::Output {
            generation: g,
            flags,
            data,
        }) if g == generation => {
            if flags & FLAG_REPLAY != 0 {
                let Some(complete) = decoding.replay.push(flags, &data) else {
                    return Ok(0);
                };
                let cursor = decoding
                    .pending_history
                    .take()
                    .filter(|_| complete.ghostty_snapshot);
                let mut restored = if complete.ghostty_snapshot {
                    match &cursor {
                        Some(cursor) => Vt::restore_paged(&complete.data, cursor.steps),
                        None => Vt::restore(&complete.data),
                    }
                    .map_err(|error| error.to_string())?
                } else {
                    let (cols, rows) = decoding.pty.unwrap_or_else(|| {
                        screen.lock().unwrap().as_ref().map_or((80, 24), |vt| {
                            (vt.frame().cols.max(1), vt.frame().rows.max(1))
                        })
                    });
                    let mut vt = Vt::new(cols, rows).map_err(|error| error.to_string())?;
                    vt.write(&complete.data);
                    vt
                };
                if decoding.atomic {
                    let frame = restored.update().map_err(|error| error.to_string())?;
                    let expected = decoding
                        .pending
                        .as_ref()
                        .map(|pending| pending.grid)
                        .or(decoding.pty);
                    if expected.is_some_and(|grid| grid != (frame.cols, frame.rows)) {
                        decoding.resync_requested = true;
                        return Ok(0);
                    }
                    decoding.pending = None;
                } else if let Some((cols, rows)) = decoding.pty {
                    restored
                        .resize(cols, rows, 0, 0)
                        .map_err(|error| error.to_string())?;
                }
                if let Some(theme) = theme.lock().unwrap().as_ref() {
                    restored.set_theme(theme);
                }
                {
                    let mut current = history.lock().unwrap();
                    *screen.lock().unwrap() = Some(restored);
                    *current = cursor.clone();
                }
                if let Some(history) = cursor {
                    on_event(Event::Replay {
                        generation,
                        data: complete.data.into(),
                        history,
                    });
                }
                on_event(Event::Online);
                on_event(Event::Changed);
                return Ok(0);
            }
            let mut guard = screen.lock().unwrap();
            let Some(vt) = guard.as_mut() else {
                return Ok(0);
            };
            let frozen = decoding.atomic && decoding.pending.is_some();
            if !frozen {
                vt.write(&data);
            }
            drop(guard);
            for found in decoding.osc.push(&data) {
                on_event(match found {
                    crate::osc::Osc::Copy(text) => Event::Clipboard(text),
                    crate::osc::Osc::Command(command) => Event::Command(command),
                });
            }
            if !frozen {
                on_event(Event::Changed);
            }
            Ok(u32::try_from(data.len()).unwrap_or(u32::MAX))
        }
        Some(Incoming::PtySize {
            generation: g,
            cols,
            rows,
        }) if g == generation => {
            decoding.pty = Some((cols, rows));
            if let Some(vt) = screen.lock().unwrap().as_mut() {
                if decoding.atomic {
                    let frame = vt.update().map_err(|error| error.to_string())?;
                    let grid = (cols, rows);
                    if decoding
                        .pending
                        .as_ref()
                        .is_none_or(|pending| pending.claim.is_none())
                        && decoding
                            .pending
                            .as_ref()
                            .map_or((frame.cols, frame.rows) != grid, |pending| {
                                pending.grid != grid
                            })
                    {
                        decoding.pending = Some(Pending { grid, claim: None });
                        decoding.resync_requested = true;
                    }
                } else {
                    vt.resize(cols, rows, 0, 0)
                        .map_err(|error| error.to_string())?;
                }
            }
            on_event(Event::PtySize { cols, rows });
            on_event(Event::Changed);
            Ok(0)
        }
        Some(Incoming::Ownership(ownership)) if ownership.generation == generation => {
            if decoding.atomic && ownership.owner != viewer {
                let grid = (ownership.cols, ownership.rows);
                if decoding.pending.as_ref().is_some_and(|pending| {
                    pending
                        .claim
                        .is_some_and(|claim| ownership.acknowledgment >= claim)
                }) {
                    decoding.pending = Some(Pending { grid, claim: None });
                    decoding.resync_requested = true;
                }
            }
            on_event(Event::Ownership {
                local: ownership.owner == viewer,
                cols: ownership.cols,
                rows: ownership.rows,
            });
            Ok(0)
        }
        _ => Ok(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn following_a_size_reversal_accepts_the_replay_back_at_the_displayed_grid() {
        const GENERATION: u64 = 7;
        const VIEWER: u64 = 11;
        const OUTPUT: u8 = 0x01;
        const SHOWN: (u16, u16) = (40, 6);
        let mut worker = pm_ghostty::Terminal::new(SHOWN.0, SHOWN.1).unwrap();
        worker.write(b"still displayed");
        let snapshot = worker.snapshot().unwrap();
        let screen = Mutex::new(Some(Vt::restore(&snapshot).unwrap()));
        let theme = Mutex::new(None);
        let history = Mutex::new(None);
        let mut decoding = Decoding {
            atomic: true,
            ..Decoding::default()
        };
        let events = Mutex::new(Vec::new());
        let on_event = |event| events.lock().unwrap().push(event);
        for (cols, rows) in [(60, 8), SHOWN] {
            handle(
                GENERATION,
                VIEWER,
                &protocol::resize(GENERATION, cols, rows),
                &screen,
                &theme,
                &mut decoding,
                &on_event,
                &history,
            )
            .unwrap();
        }
        let flags = protocol::FLAG_REPLAY
            | protocol::FLAG_REPLAY_START
            | protocol::FLAG_REPLAY_END
            | protocol::FLAG_REPLAY_SNAPSHOT
            | protocol::FLAG_REPLAY_GHOSTTY;
        let frame = [
            &[OUTPUT][..],
            &GENERATION.to_le_bytes(),
            &[flags],
            &snapshot,
        ]
        .concat();
        handle(
            GENERATION,
            VIEWER,
            &frame,
            &screen,
            &theme,
            &mut decoding,
            &on_event,
            &history,
        )
        .unwrap();
        assert!(events.lock().unwrap().contains(&Event::Online));
        assert_eq!(
            screen
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .update()
                .unwrap()
                .row_text(0),
            "still displayed"
        );
    }
}
