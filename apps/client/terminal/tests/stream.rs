//! The socket client against a stand-in controller speaking the same frames.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pm_native_terminal::protocol::{
    self, FLAG_REPLAY, FLAG_REPLAY_END, FLAG_REPLAY_GHOSTTY, FLAG_REPLAY_SNAPSHOT,
    FLAG_REPLAY_START,
};
use pm_native_terminal::stream::{Attach, Event, Stream};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

const GENERATION: u64 = 3;
const VIEWER: u64 = 11;
const WAIT: Duration = Duration::from_secs(5);

fn output(flags: u8, data: &[u8]) -> Message {
    let frame = [&[0x01][..], &GENERATION.to_le_bytes(), &[flags], data].concat();
    Message::Binary(frame.into())
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !check() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
// The handshake callback's error type is tungstenite's own, and large.
#[allow(clippy::result_large_err)]
async fn a_snapshot_replay_then_live_output_build_the_screen_and_input_reaches_the_controller() {
    let mut worker = pm_ghostty::Terminal::new(40, 6).unwrap();
    worker.write(b"restored from \x1b[32mthe worker\x1b[0m\r\n$ ");
    let snapshot = worker.snapshot().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let seen = received.clone();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_hdr_async(
            tcp,
            |request: &Request, mut response: Response| {
                let asked = request
                    .headers()
                    .get("Sec-WebSocket-Protocol")
                    .and_then(|v| v.to_str().ok());
                assert_eq!(asked, Some(protocol::SUBPROTOCOL));
                assert!(request
                    .uri()
                    .query()
                    .unwrap_or("")
                    .contains("ticket=one-use"));
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            },
        )
        .await
        .unwrap();
        let (half, rest) = snapshot.split_at(snapshot.len() / 2);
        let flags = FLAG_REPLAY | FLAG_REPLAY_SNAPSHOT | FLAG_REPLAY_GHOSTTY;
        socket
            .send(output(flags | FLAG_REPLAY_START, half))
            .await
            .unwrap();
        socket
            .send(output(flags | FLAG_REPLAY_END, rest))
            .await
            .unwrap();
        socket.send(output(0, b"echo live")).await.unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if let Message::Binary(frame) = message {
                seen.lock().unwrap().push(frame.to_vec());
            }
        }
    });

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    let stream = Stream::open(
        Attach {
            url: format!("ws://127.0.0.1:{port}/ws/terminal/7?generation={GENERATION}&viewer={VIEWER}&ticket=one-use"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: None,
            claims: Default::default(),
        },
        move |event| log.lock().unwrap().push(event),
    );
    let screen = stream.screen();
    let row = |y: u16| {
        let mut guard = screen.lock().unwrap();
        guard
            .as_mut()
            .map(|vt| vt.update().unwrap().row_text(y))
            .unwrap_or_default()
    };
    eventually("the live output on the restored screen", || {
        row(1) == "$ echo live"
    })
    .await;
    assert_eq!(row(0), "restored from the worker");
    assert!(events.lock().unwrap().contains(&Event::Changed));

    stream.input(b"ls\r".to_vec(), true);
    stream.claim(100, 30);
    eventually("the ack, the input and the claim", || {
        received.lock().unwrap().len() >= 3
    })
    .await;
    let frames = received.lock().unwrap().clone();
    assert_eq!(
        frames[0],
        protocol::ack(GENERATION, "echo live".len() as u32),
        "live output is acknowledged"
    );
    assert_eq!(frames[1], protocol::input(GENERATION, b"ls\r", true));
    assert_eq!(frames[2], protocol::resize_request(GENERATION, 1, 100, 30));
    drop(stream);
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::result_large_err)]
async fn claims_count_on_from_earlier_sockets_and_program_copies_are_reported() {
    const EARLIER_CLAIMS: u64 = 4;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let query: Arc<Mutex<String>> = Arc::default();
    let seen_query = query.clone();
    let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let seen = received.clone();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_hdr_async(
            tcp,
            |request: &Request, mut response: Response| {
                *seen_query.lock().unwrap() = request.uri().query().unwrap_or("").to_string();
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            },
        )
        .await
        .unwrap();
        socket
            .send(output(
                FLAG_REPLAY | FLAG_REPLAY_START | FLAG_REPLAY_END,
                b"$ ",
            ))
            .await
            .unwrap();
        socket
            .send(output(0, b"\x1b]52;c;Y29waWVk\x07"))
            .await
            .unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if let Message::Binary(frame) = message {
                seen.lock().unwrap().push(frame.to_vec());
            }
        }
    });
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    let stream = Stream::open(
        Attach {
            url: format!("ws://127.0.0.1:{port}/ws/terminal/7?generation={GENERATION}&viewer={VIEWER}&ticket=t"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: Some((120, 40)),
            claims: Arc::new(AtomicU64::new(EARLIER_CLAIMS)),
        },
        move |event| log.lock().unwrap().push(event),
    );
    eventually("the program's copy", || {
        events
            .lock()
            .unwrap()
            .contains(&Event::Clipboard("copied".into()))
    })
    .await;
    assert!(
        query
            .lock()
            .unwrap()
            .ends_with(&format!("&cols=120&rows=40&claim={}", EARLIER_CLAIMS + 1)),
        "query was {}",
        query.lock().unwrap()
    );
    stream.claim(100, 30);
    eventually("the later claim", || {
        received.lock().unwrap().iter().any(|f| f[0] == 0x08)
    })
    .await;
    let claim = received
        .lock()
        .unwrap()
        .iter()
        .find(|f| f[0] == 0x08)
        .cloned()
        .unwrap();
    assert_eq!(
        claim,
        protocol::resize_request(GENERATION, EARLIER_CLAIMS + 2, 100, 30),
        "a later claim counts on from the URL's"
    );
    drop(stream);
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::result_large_err)]
async fn a_replay_reports_online_and_a_refusal_carries_its_close_code() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket =
            tokio_tungstenite::accept_hdr_async(tcp, |_: &Request, mut response: Response| {
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            })
            .await
            .unwrap();
        socket
            .send(output(
                FLAG_REPLAY | FLAG_REPLAY_START | FLAG_REPLAY_END,
                b"$ ",
            ))
            .await
            .unwrap();
        socket
            .close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame {
                code: INCOMPATIBLE.into(),
                reason: "terminal engine mismatch".into(),
            }))
            .await
            .unwrap();
    });
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    let _stream = Stream::open(
        Attach {
            url: format!("ws://127.0.0.1:{port}/ws/terminal/7?generation={GENERATION}&viewer={VIEWER}&ticket=t"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: None,
            claims: Default::default(),
        },
        move |event| log.lock().unwrap().push(event),
    );
    eventually("the close", || {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::Closed { .. }))
    })
    .await;
    let events = events.lock().unwrap();
    assert!(events.contains(&Event::Online));
    assert!(events.contains(&Event::Closed {
        reason: "terminal engine mismatch".into(),
        code: Some(INCOMPATIBLE),
    }));
    server.abort();
}

/// The controller's close code for a worker whose terminal engine differs.
const INCOMPATIBLE: u16 = 4412;

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::result_large_err)]
async fn a_snapshot_saved_at_another_width_takes_the_size_sent_before_it() {
    let mut worker = pm_ghostty::Terminal::new(SNAPSHOT_COLS, 6).unwrap();
    worker.write(b"0123456789abcdefghij");
    let snapshot = worker.snapshot().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket =
            tokio_tungstenite::accept_hdr_async(tcp, |_: &Request, mut response: Response| {
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            })
            .await
            .unwrap();
        socket
            .send(Message::Binary(
                protocol::resize(GENERATION, PTY_COLS, PTY_ROWS).into(),
            ))
            .await
            .unwrap();
        let flags = FLAG_REPLAY | FLAG_REPLAY_SNAPSHOT | FLAG_REPLAY_GHOSTTY;
        socket
            .send(output(
                flags | FLAG_REPLAY_START | FLAG_REPLAY_END,
                &snapshot,
            ))
            .await
            .unwrap();
        while socket.next().await.is_some() {}
    });
    let stream = Stream::open(
        Attach {
            url: format!("ws://127.0.0.1:{port}/ws/terminal/7?generation={GENERATION}&viewer={VIEWER}&ticket=t"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: None,
            claims: Default::default(),
        },
        |_| {},
    );
    let screen = stream.screen();
    let grid = || {
        let mut guard = screen.lock().unwrap();
        guard.as_mut().map(|vt| {
            let frame = vt.update().unwrap();
            (frame.cols, frame.rows, frame.row_text(0))
        })
    };
    eventually("the restored screen", || grid().is_some()).await;
    assert_eq!(
        grid(),
        Some((PTY_COLS, PTY_ROWS, "0123456789abcdefghij".into())),
        "the narrow snapshot's wrapped line fills the PTY's width"
    );
    drop(stream);
    server.abort();
}

const SNAPSHOT_COLS: u16 = 10;
const PTY_COLS: u16 = 40;
const PTY_ROWS: u16 = 12;

#[tokio::test(flavor = "multi_thread")]
async fn paged_replays_preserve_live_output_and_reject_pages_after_replacement() {
    const ENVELOPE_BYTES: usize = 10;
    const RECORD_HEADER_BYTES: usize = 10;
    const PAGE: u16 = 3;
    const READY: u16 = 5;
    const FINISH: u16 = 6;
    const IMAGE: u16 = 9;
    let mut worker = pm_ghostty::Terminal::new(40, 6).unwrap();
    for line in 0..2000 {
        worker.write(format!("history {line:04}\r\n").as_bytes());
    }
    let snapshot = worker.snapshot().unwrap();
    let mut offset = ENVELOPE_BYTES;
    let mut prefix_end = 0;
    let mut steps = 0;
    while offset < snapshot.len() {
        let tag = u16::from_le_bytes(snapshot[offset..offset + 2].try_into().unwrap());
        let length =
            u32::from_le_bytes(snapshot[offset + 2..offset + 6].try_into().unwrap()) as usize;
        offset += RECORD_HEADER_BYTES + length;
        if tag == READY {
            prefix_end = offset;
        } else if prefix_end != 0 && matches!(tag, PAGE | IMAGE | FINISH) {
            steps += 1;
        }
    }
    assert!(prefix_end > ENVELOPE_BYTES);
    let prefix = snapshot[..prefix_end].to_vec();
    let pages = snapshot[prefix_end..].to_vec();
    let expected_prefix = prefix.clone();
    let expected = pm_native_terminal::stream::HistoryCursor {
        snapshot_id: "paged-test".into(),
        cursor: 0,
        steps: 0,
        has_more: true,
    };
    let cursor = expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket =
            tokio_tungstenite::accept_hdr_async(tcp, |_: &Request, mut response: Response| {
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            })
            .await
            .unwrap();
        socket
            .send(Message::Text(
                serde_json::json!({"type":"terminal-history","history":cursor})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let flags = FLAG_REPLAY
            | FLAG_REPLAY_START
            | FLAG_REPLAY_END
            | FLAG_REPLAY_SNAPSHOT
            | FLAG_REPLAY_GHOSTTY;
        socket.send(output(flags, &prefix)).await.unwrap();
        socket.send(output(0, b"live after prefix")).await.unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if let Message::Binary(bytes) = message {
                if bytes.as_ref() == protocol::resync(GENERATION) {
                    socket.send(output(flags, &snapshot)).await.unwrap();
                }
            }
        }
    });
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    let stream = Stream::open(
        Attach {
            url: format!("ws://127.0.0.1:{port}/?generation={GENERATION}"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: None,
            claims: Default::default(),
        },
        move |event| log.lock().unwrap().push(event),
    );
    let screen = stream.screen();
    eventually("the paged replay and live output", || {
        stream.history().as_ref() == Some(&expected)
            && screen
                .lock()
                .unwrap()
                .as_mut()
                .is_some_and(|vt| vt.update().unwrap().row_text(5) == "live after prefix")
    })
    .await;
    assert!(events.lock().unwrap().contains(&Event::Replay {
        generation: GENERATION,
        data: expected_prefix.into(),
        history: expected.clone()
    }));
    let next = pm_native_terminal::stream::HistoryCursor {
        snapshot_id: expected.snapshot_id.clone(),
        cursor: steps,
        steps,
        has_more: false,
    };
    let mut invalid = next.clone();
    invalid.cursor += 1;
    assert!(stream.append_history(&expected, invalid, &pages).is_err());
    assert!(stream
        .append_history(&expected, next.clone(), &pages)
        .unwrap());
    assert_eq!(stream.history(), Some(next));
    assert_eq!(
        screen
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .update()
            .unwrap()
            .row_text(5),
        "live after prefix"
    );
    stream.resync();
    eventually("the replacement replay without history metadata", || {
        stream.history().is_none()
    })
    .await;
    assert!(!stream
        .append_history(&expected, expected.clone(), &pages)
        .unwrap());
    drop(stream);
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn atomic_resize_retains_the_old_frame_until_a_matching_replay_and_skips_unchanged_resync() {
    const SOURCE: (u16, u16) = (40, 6);
    const TARGET: (u16, u16) = (60, 8);
    const OWNERSHIP: u8 = 0x07;
    const INTERMEDIATE: &[u8] = b"\x1b[2J\x1b[HINTERMEDIATE REDRAW";
    let mut old = pm_ghostty::Terminal::new(SOURCE.0, SOURCE.1).unwrap();
    old.write(b"OLD FRAME\r\nREADY");
    let old_snapshot = old.snapshot().unwrap();
    let mut new = pm_ghostty::Terminal::new(TARGET.0, TARGET.1).unwrap();
    new.write(b"SETTLED FRAME\r\nREADY");
    let new_snapshot = new.snapshot().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release, wait_release) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket =
            tokio_tungstenite::accept_hdr_async(tcp, |_: &Request, mut response: Response| {
                response.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    protocol::SUBPROTOCOL.parse().unwrap(),
                );
                Ok(response)
            })
            .await
            .unwrap();
        let flags = FLAG_REPLAY
            | FLAG_REPLAY_SNAPSHOT
            | FLAG_REPLAY_GHOSTTY
            | FLAG_REPLAY_START
            | FLAG_REPLAY_END;
        socket.send(output(flags, &old_snapshot)).await.unwrap();
        let claim = protocol::resize_request(GENERATION, 1, TARGET.0, TARGET.1);
        let mut claimed = false;
        loop {
            let message = socket
                .next()
                .await
                .expect("resize connection closed")
                .unwrap();
            let Message::Binary(frame) = message else {
                continue;
            };
            if frame.as_ref() == claim {
                claimed = true;
            }
            if frame.as_ref() == protocol::resync(GENERATION) {
                assert!(claimed);
                break;
            }
        }
        socket
            .send(Message::Binary(
                protocol::resize(GENERATION, TARGET.0, TARGET.1).into(),
            ))
            .await
            .unwrap();
        socket.send(output(0, INTERMEDIATE)).await.unwrap();
        socket.send(output(flags, &old_snapshot)).await.unwrap();
        let owner = [
            &[OWNERSHIP][..],
            &GENERATION.to_le_bytes(),
            &1_u64.to_le_bytes(),
            &VIEWER.to_le_bytes(),
            &1_u64.to_le_bytes(),
            &TARGET.0.to_le_bytes(),
            &TARGET.1.to_le_bytes(),
        ]
        .concat();
        socket.send(Message::Binary(owner.into())).await.unwrap();
        wait_release.await.unwrap();
        socket.send(output(flags, &new_snapshot)).await.unwrap();
        let unchanged = protocol::resize_request(GENERATION, 2, TARGET.0, TARGET.1);
        let mut same_claim_seen = false;
        let mut redraw_acknowledged = false;
        while let Some(Ok(Message::Binary(frame))) = socket.next().await {
            if frame.as_ref() == protocol::ack(GENERATION, INTERMEDIATE.len() as u32) {
                redraw_acknowledged = true;
            }
            if frame.as_ref() == unchanged {
                same_claim_seen = true;
            }
            if same_claim_seen {
                assert_ne!(frame.as_ref(), protocol::resync(GENERATION));
            }
            if frame.as_ref() == protocol::input(GENERATION, b"done", false) {
                assert!(same_claim_seen);
                assert!(redraw_acknowledged);
                return;
            }
        }
        panic!("the unchanged claim and following input never arrived");
    });
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    let stream = Stream::open_on_atomic(
        &tokio::runtime::Handle::current(),
        Attach {
            url: format!("ws://127.0.0.1:{port}/?generation={GENERATION}"),
            generation: GENERATION,
            viewer: VIEWER,
            claim: None,
            claims: Default::default(),
        },
        move |event| log.lock().unwrap().push(event),
    );
    let screen = stream.screen();
    eventually("the original replay", || {
        events.lock().unwrap().contains(&Event::Online)
    })
    .await;
    let original = screen
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update()
        .unwrap()
        .clone();
    stream.claim(TARGET.0, TARGET.1);
    eventually("all intermediate frames and stale replay", || {
        events.lock().unwrap().contains(&Event::Ownership {
            local: true,
            cols: TARGET.0,
            rows: TARGET.1,
        })
    })
    .await;
    let frozen = screen
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update()
        .unwrap()
        .clone();
    assert_eq!((frozen.cols, frozen.rows), SOURCE);
    assert_eq!(frozen.cells, original.cells);
    assert_eq!(
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| **event == Event::Online)
            .count(),
        1
    );
    release.send(()).unwrap();
    eventually("the matching settled replay", || {
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| **event == Event::Online)
            .count()
            == 2
    })
    .await;
    let settled = screen
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .update()
        .unwrap()
        .clone();
    assert_eq!((settled.cols, settled.rows), TARGET);
    assert_eq!(settled.row_text(0), "SETTLED FRAME");
    stream.claim(TARGET.0, TARGET.1);
    stream.input(b"done".to_vec(), false);
    tokio::time::timeout(WAIT, server).await.unwrap().unwrap();
}
