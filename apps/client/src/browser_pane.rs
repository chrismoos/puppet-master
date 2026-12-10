#[cfg(not(target_arch = "wasm32"))]
use futures::StreamExt;
use futures::{SinkExt, Stream};
use iced::widget::image::Handle;
use iced_runtime::image::Allocation;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StreamKey {
    pub url: String,
    pub retry: u64,
}

#[derive(Clone, Debug)]
pub enum Update {
    Status(Status),
    Frame(Handle),
    Reconnecting,
    Disconnected,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Status {
    pub state: String,
    pub url: Option<String>,
    pub action: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Default)]
pub struct Viewport {
    pub status: Status,
    pub frame: Option<Handle>,
    resident: Option<Allocation>,
    allocating: bool,
    cleared: bool,
    queued: Option<Handle>,
}

impl Viewport {
    /// Applies `update` and returns a frame to allocate before it is shown.
    ///
    /// wgpu uploads an image over 2 MiB on a background thread and draws
    /// nothing for it until the upload lands, so a frame is shown only once
    /// its allocation is resident.
    pub fn apply(&mut self, update: Update) -> Option<Handle> {
        match update {
            Update::Status(status) => {
                if status.state == "empty" {
                    self.frame = None;
                    self.resident = None;
                    self.queued = None;
                    self.cleared = self.allocating;
                }
                self.status = status;
                None
            }
            Update::Frame(frame) if cfg!(target_arch = "wasm32") => {
                self.frame = Some(frame);
                None
            }
            Update::Frame(frame) if self.allocating => {
                self.queued = Some(frame);
                None
            }
            Update::Frame(frame) => {
                self.allocating = true;
                Some(frame)
            }
            Update::Reconnecting => {
                self.status.state = "reconnecting".into();
                None
            }
            Update::Disconnected => {
                self.status.state = "disconnected".into();
                None
            }
        }
    }

    /// Shows a frame whose allocation finished and returns the next one to allocate.
    pub fn allocated(&mut self, allocation: Option<Allocation>) -> Option<Handle> {
        if let Some(allocation) = allocation.filter(|_| !self.cleared) {
            self.frame = Some(allocation.handle().clone());
            self.resident = Some(allocation);
        }
        self.cleared = false;
        self.allocating = self.queued.is_some();
        self.queued.take()
    }
}

pub fn stream_url(page: &str) -> Option<String> {
    let page = url::Url::parse(page).ok()?;
    let mut url = page.join("stream").ok()?;
    url.set_query(page.query());
    let scheme = match url.scheme() {
        "http" => "ws",
        "https" => "wss",
        _ => return None,
    };
    url.set_scheme(scheme).ok()?;
    Some(url.into())
}

fn status(text: &str) -> Option<Update> {
    serde_json::from_str(text).ok().map(Update::Status)
}

const MAX_FRAME_SIDE: u32 = 8192;

fn frame(bytes: &[u8]) -> Option<Update> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_FRAME_SIDE);
    limits.max_image_height = Some(MAX_FRAME_SIDE);
    reader.limits(limits);
    let frame = reader.decode().ok()?.into_rgba8();
    let (width, height) = frame.dimensions();
    Some(Update::Frame(Handle::from_rgba(
        width,
        height,
        frame.into_raw(),
    )))
}

const MAX_RECONNECTS: usize = 3;
const RECONNECT_MILLIS: u32 = 1500;

pub fn stream(key: &StreamKey) -> impl Stream<Item = crate::Message> {
    let key = key.clone();
    iced::stream::channel(1, async move |mut output| {
        for attempt in 0..=MAX_RECONNECTS {
            if attempt != 0 {
                if output
                    .send(crate::Message::BrowserPane(
                        key.clone(),
                        Update::Reconnecting,
                    ))
                    .await
                    .is_err()
                {
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                tokio::time::sleep(std::time::Duration::from_millis(RECONNECT_MILLIS.into())).await;
                #[cfg(target_arch = "wasm32")]
                gloo_timers::future::TimeoutFuture::new(RECONNECT_MILLIS).await;
            }
            if receive(&key.url, &mut output, &key).await {
                break;
            }
        }
        let _ = output
            .send(crate::Message::BrowserPane(key, Update::Disconnected))
            .await;
        std::future::pending::<()>().await;
    })
}

#[cfg(not(target_arch = "wasm32"))]
async fn receive(
    url: &str,
    output: &mut futures::channel::mpsc::Sender<crate::Message>,
    key: &StreamKey,
) -> bool {
    use tokio_tungstenite::tungstenite::Message;
    let Ok((mut socket, _)) = tokio_tungstenite::connect_async(url).await else {
        return false;
    };
    while let Some(Ok(message)) = socket.next().await {
        let update = match message {
            Message::Text(text) => status(&text),
            Message::Binary(bytes) => frame(&bytes),
            Message::Close(reason) => {
                use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
                return reason.is_some_and(|reason| reason.code == CloseCode::Normal);
            }
            _ => None,
        };
        if let Some(update) = update {
            if output
                .send(crate::Message::BrowserPane(key.clone(), update))
                .await
                .is_err()
            {
                break;
            }
        }
    }
    false
}

#[cfg(target_arch = "wasm32")]
async fn receive(
    url: &str,
    output: &mut futures::channel::mpsc::Sender<crate::Message>,
    key: &StreamKey,
) -> bool {
    use wasm_bindgen::{closure::Closure, JsCast};
    use web_sys::{BinaryType, CloseEvent, Event, MessageEvent, WebSocket};

    struct Socket(WebSocket);
    impl Drop for Socket {
        fn drop(&mut self) {
            self.0.set_onmessage(None);
            self.0.set_onclose(None);
            self.0.set_onerror(None);
            let _ = self.0.close();
        }
    }

    let Ok(socket) = WebSocket::new(url) else {
        return false;
    };
    let (frames, mut receiver) = tokio::sync::watch::channel(None);
    let (statuses, mut status_receiver) = tokio::sync::watch::channel(None);
    let (closed, mut closing) = tokio::sync::watch::channel(None);
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let data = event.data();
        if let Some(text) = data.as_string() {
            statuses.send_replace(status(&text));
        } else {
            frames.send_replace(Some(data));
        }
    });
    let failed = closed.clone();
    let error = Closure::<dyn FnMut(Event)>::new(move |_| {
        failed.send_replace(Some(false));
    });
    let ended = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
        closed.send_replace(Some(event.code() == 1000));
    });
    let socket = Socket(socket);
    socket.0.set_binary_type(BinaryType::Arraybuffer);
    socket
        .0
        .set_onmessage(Some(message.as_ref().unchecked_ref()));
    socket.0.set_onclose(Some(ended.as_ref().unchecked_ref()));
    socket.0.set_onerror(Some(error.as_ref().unchecked_ref()));
    loop {
        let update = tokio::select! {
            _ = closing.changed() => return closing.borrow().unwrap_or(false),
            result = status_receiver.changed() => {
                if result.is_err() { break; }
                status_receiver.borrow_and_update().clone()
            }
            result = receiver.changed() => {
                if result.is_err() { break; }
                let data = receiver.borrow_and_update().clone();
                data.and_then(|data| frame(&js_sys::Uint8Array::new(&data).to_vec()))
            }
        };
        if let Some(update) = update {
            if output
                .send(crate::Message::BrowserPane(key.clone(), update))
                .await
                .is_err()
            {
                break;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_url_preserves_forward_mount_and_pane_version() {
        assert_eq!(
            stream_url("https://controller.test/forwards/3/pane-pages/token/?v=5").as_deref(),
            Some("wss://controller.test/forwards/3/pane-pages/token/stream?v=5"),
        );
    }

    #[tokio::test]
    async fn subscription_receives_status_frame_and_normal_close() {
        use tokio_tungstenite::tungstenite::Message;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            socket
                .send(Message::Text(r#"{"state":"live"}"#.into()))
                .await
                .unwrap();
            socket.send(Message::Binary(jpeg().into())).await.unwrap();
            socket.send(Message::Close(Some(
                tokio_tungstenite::tungstenite::protocol::CloseFrame {
                    code: tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Normal,
                    reason: "".into(),
                },
            ))).await.unwrap();
        });
        let key = StreamKey {
            url: format!("ws://{address}/pane-pages/token/stream"),
            retry: 0,
        };
        let stream = stream(&key);
        futures::pin_mut!(stream);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            assert!(matches!(stream.next().await, Some(crate::Message::BrowserPane(_, Update::Status(status))) if status.state == "live"));
            assert!(matches!(stream.next().await, Some(crate::Message::BrowserPane(_, Update::Frame(_)))));
            assert!(matches!(stream.next().await, Some(crate::Message::BrowserPane(_, Update::Disconnected))));
            server.await.unwrap();
        }).await.unwrap();
    }

    fn jpeg() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[255, 0, 0], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        bytes
    }

    #[test]
    fn browser_status_and_jpeg_update_the_viewport() {
        let bytes = jpeg();
        let mut viewport = Viewport::default();
        viewport.apply(status(r#"{"state":"live","width":1,"height":1}"#).unwrap());
        let pending = viewport.apply(frame(&bytes).unwrap()).unwrap();
        assert!(viewport.frame.is_none());
        assert!(viewport.allocated(Some(resident(&pending))).is_none());
        assert_eq!(viewport.status.width, Some(1));
        assert_eq!(viewport.frame.as_ref().map(Handle::id), Some(pending.id()));
        viewport.apply(Update::Disconnected);
        assert_eq!(viewport.status.state, "disconnected");
        viewport.apply(status(r#"{"state":"empty"}"#).unwrap());
        assert!(viewport.frame.is_none());
        assert!(frame(b"not a jpeg").is_none());
    }

    fn rgba() -> Handle {
        Handle::from_rgba(1, 1, vec![0, 0, 0, 255])
    }

    fn resident(handle: &Handle) -> Allocation {
        #[allow(unsafe_code)]
        unsafe {
            iced::advanced::image::allocate(handle, iced::Size::new(1, 1))
        }
    }

    #[test]
    fn the_shown_frame_stays_until_the_newest_frame_is_resident() {
        let mut viewport = Viewport::default();
        let first = viewport.apply(Update::Frame(rgba())).unwrap();
        viewport.allocated(Some(resident(&first)));
        let second = viewport.apply(Update::Frame(rgba())).unwrap();
        assert!(viewport.apply(Update::Frame(rgba())).is_none());
        let newest = rgba();
        assert!(viewport.apply(Update::Frame(newest.clone())).is_none());
        assert_eq!(viewport.frame.as_ref().map(Handle::id), Some(first.id()));
        let next = viewport.allocated(Some(resident(&second))).unwrap();
        assert_eq!(next.id(), newest.id());
        assert_eq!(viewport.frame.as_ref().map(Handle::id), Some(second.id()));
        assert!(viewport.allocated(None).is_none());
        assert_eq!(viewport.frame.as_ref().map(Handle::id), Some(second.id()));
        assert!(viewport.apply(Update::Frame(rgba())).is_some());
    }

    #[test]
    fn an_empty_browser_drops_the_frame_being_allocated() {
        let mut viewport = Viewport::default();
        let pending = viewport.apply(Update::Frame(rgba())).unwrap();
        viewport.apply(status(r#"{"state":"empty"}"#).unwrap());
        assert!(viewport.allocated(Some(resident(&pending))).is_none());
        assert!(viewport.frame.is_none());
        assert!(viewport.apply(Update::Frame(rgba())).is_some());
    }
}
