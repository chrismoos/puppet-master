#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub snapshot_id: String,
    pub cursor: usize,
    pub steps: usize,
    pub has_more: bool,
}

impl HistoryCursor {
    pub fn follows(&self, previous: &Self) -> bool {
        previous.has_more
            && self.snapshot_id == previous.snapshot_id
            && previous.cursor.checked_add(self.steps) == Some(self.cursor)
            && (self.steps != 0 || !self.has_more)
    }
}

/// What the socket reports back to whoever shows the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The screen changed and should be drawn again.
    Changed,
    Replay {
        generation: u64,
        data: std::sync::Arc<[u8]>,
        history: HistoryCursor,
    },
    /// The controller reports the current PTY grid.
    PtySize { cols: u16, rows: u16 },
    /// Which viewer owns the size: this one when `local`.
    Ownership { local: bool, cols: u16, rows: u16 },
    /// A program copied text to the clipboard (OSC 52).
    Clipboard(String),
    /// The shell reported the program now in the foreground.
    Command(String),
    /// A full replay arrived: the screen is current.
    Online,
    /// The socket closed; a new ticket is needed to attach again. `code` is
    /// the close frame's code when the controller sent one.
    Closed { reason: String, code: Option<u16> },
}

pub struct Attach {
    /// The socket URL with its ticket, such as
    /// `wss://pm.example.com/ws/terminal/7?generation=2&viewer=5&ticket=…`.
    pub url: String,
    pub generation: u64,
    pub viewer: u64,
    /// The grid to claim as the socket opens, as the browser's first connect does.
    pub claim: Option<(u16, u16)>,
    /// The viewer's newest claim request id, shared by every socket it opens,
    /// because the controller ignores a claim no newer than one it acknowledged.
    pub claims: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
