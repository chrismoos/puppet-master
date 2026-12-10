//! The terminal's screen state, held by libghostty-vt, and the frames of
//! cells a renderer draws from it.

use std::ffi::c_void;
use std::fmt;
use std::ptr;

use crate::ffi;

/// Codepoints a single cell's grapheme is expected to fit in; a longer one
/// is read again into a buffer of its exact size.
const GRAPHEME_CAPACITY: usize = 16;
const MAX_CONTINUATION_BYTES: usize = 65 * 1024 * 1024;

#[derive(Debug)]
pub struct Error {
    call: &'static str,
    code: ffi::GhosttyResult,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} failed with libghostty result {}",
            self.call, self.code
        )
    }
}

impl std::error::Error for Error {}

fn check(call: &'static str, code: ffi::GhosttyResult) -> Result<(), Error> {
    if code == ffi::GhosttyResult_GHOSTTY_SUCCESS {
        Ok(())
    } else {
        Err(Error { call, code })
    }
}

pub use crate::frame::*;

struct SnapshotReader {
    bytes: Vec<u8>,
    offset: usize,
}
struct HistoryDecoder {
    decoder: ffi::GhosttySnapshotDecoder,
    reader: Box<SnapshotReader>,
}
unsafe extern "C" fn read_snapshot(
    userdata: *mut c_void,
    buffer: *mut u8,
    capacity: usize,
    out_read: *mut usize,
) -> bool {
    if userdata.is_null() || out_read.is_null() || (buffer.is_null() && capacity != 0) {
        return false;
    }
    let reader = unsafe { &mut *userdata.cast::<SnapshotReader>() };
    let count = capacity.min(reader.bytes.len().saturating_sub(reader.offset));
    unsafe {
        *out_read = count;
    }
    if count == 0 {
        return capacity == 0;
    }
    unsafe {
        ptr::copy_nonoverlapping(reader.bytes.as_ptr().add(reader.offset), buffer, count);
    }
    reader.offset += count;
    true
}
fn configure_snapshot_decoder(decoder: ffi::GhosttySnapshotDecoder) -> Result<(), Error> {
    let retain = true;
    check("ghostty_snapshot_decoder_set(max continuation)", unsafe {
        ffi::ghostty_snapshot_decoder_set(
            decoder,
            ffi::GhosttySnapshotDecoderOption_GHOSTTY_SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES,
            (&MAX_CONTINUATION_BYTES as *const usize).cast(),
        )
    })?;
    check(
        "ghostty_snapshot_decoder_set(retain continuation)",
        unsafe {
            ffi::ghostty_snapshot_decoder_set(
                decoder,
                ffi::GhosttySnapshotDecoderOption_GHOSTTY_SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION,
                (&retain as *const bool).cast(),
            )
        },
    )
}
impl HistoryDecoder {
    fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        let mut history = Self {
            decoder: ptr::null_mut(),
            reader: Box::new(SnapshotReader { bytes, offset: 0 }),
        };
        check("ghostty_snapshot_decoder_new", unsafe {
            ffi::ghostty_snapshot_decoder_new(
                ptr::null(),
                &mut history.decoder,
                ffi::GhosttyReader {
                    read: Some(read_snapshot),
                    userdata: (&mut *history.reader as *mut SnapshotReader).cast(),
                },
            )
        })?;
        configure_snapshot_decoder(history.decoder)?;
        Ok(history)
    }
    fn advance(&mut self, steps: usize) -> Result<bool, Error> {
        for _ in 0..steps {
            let code = unsafe { ffi::ghostty_snapshot_decoder_next(self.decoder) };
            if code == ffi::GhosttyResult_GHOSTTY_NO_VALUE {
                self.exhausted()?;
                return Ok(true);
            }
            check("ghostty_snapshot_decoder_next", code)?;
        }
        self.exhausted()?;
        self.reader.bytes.clear();
        self.reader.offset = 0;
        Ok(false)
    }
    fn exhausted(&self) -> Result<(), Error> {
        if self.reader.offset != self.reader.bytes.len() {
            return Err(Error {
                call: "snapshot page has trailing data",
                code: ffi::GhosttyResult_GHOSTTY_INVALID_VALUE,
            });
        }
        Ok(())
    }
}
impl Drop for HistoryDecoder {
    fn drop(&mut self) {
        if !self.decoder.is_null() {
            unsafe { ffi::ghostty_snapshot_decoder_free(self.decoder) };
        }
    }
}

/// A terminal screen fed from a byte stream, with the render state that
/// turns it into frames.
pub struct Vt {
    pub(crate) terminal: ffi::GhosttyTerminal,
    pub(crate) key_encoder: ffi::GhosttyKeyEncoder,
    pub(crate) key_event: ffi::GhosttyKeyEvent,
    pub(crate) mouse_encoder: ffi::GhosttyMouseEncoder,
    pub(crate) mouse_event: ffi::GhosttyMouseEvent,
    state: ffi::GhosttyRenderState,
    rows: ffi::GhosttyRenderStateRowIterator,
    cells: ffi::GhosttyRenderStateRowCells,
    frame: Frame,
    graphemes: Vec<u32>,
    /// Rereads every row on the next update, as after the default colors changed.
    reread: bool,
    history: Option<HistoryDecoder>,
}

// The handles are owned by this value and used from one thread at a time.
unsafe impl Send for Vt {}

impl Vt {
    pub fn new(cols: u16, rows: u16) -> Result<Self, Error> {
        let mut terminal: ffi::GhosttyTerminal = ptr::null_mut();
        check("ghostty_terminal_new", unsafe {
            ffi::ghostty_terminal_new(ptr::null(), &mut terminal, cols, rows)
        })?;
        Self::around(terminal)
    }

    /// A terminal restored from a snapshot a worker encoded, the same format
    /// the browser restores.
    pub fn restore(snapshot: &[u8]) -> Result<Self, Error> {
        let mut decoder: ffi::GhosttySnapshotDecoder = ptr::null_mut();
        check("ghostty_snapshot_decoder_new_buf", unsafe {
            ffi::ghostty_snapshot_decoder_new_buf(
                ptr::null(),
                &mut decoder,
                snapshot.as_ptr(),
                snapshot.len(),
            )
        })?;
        let mut terminal: ffi::GhosttyTerminal = ptr::null_mut();
        let decoded = configure_snapshot_decoder(decoder).and_then(|()| {
            check("ghostty_snapshot_decoder_decode", unsafe {
                ffi::ghostty_snapshot_decoder_decode(decoder, &mut terminal)
            })
        });
        unsafe { ffi::ghostty_snapshot_decoder_free(decoder) };
        if let Err(error) = decoded {
            if !terminal.is_null() {
                unsafe { ffi::ghostty_terminal_free(terminal) };
            }
            return Err(error);
        }
        Self::around(terminal)
    }

    /// Restores a ready prefix and advances decoder records, not terminal rows.
    pub fn restore_paged(snapshot: &[u8], steps: usize) -> Result<Self, Error> {
        let history = HistoryDecoder::new(snapshot.to_vec())?;
        let mut terminal = ptr::null_mut();
        let ready = check("ghostty_snapshot_decoder_ready", unsafe {
            ffi::ghostty_snapshot_decoder_ready(history.decoder, &mut terminal)
        });
        if let Err(error) = ready {
            drop(history);
            if !terminal.is_null() {
                unsafe { ffi::ghostty_terminal_free(terminal) };
            }
            return Err(error);
        }
        let mut vt = Self::around_with_history(terminal, Some(history))?;
        let complete = vt.history.as_mut().unwrap().advance(steps)?;
        if complete {
            vt.history = None;
        }
        Ok(vt)
    }
    /// Appends the next page from the same snapshot without replacing live output.
    pub fn append_history(&mut self, bytes: &[u8], steps: usize) -> Result<(), Error> {
        let Some(mut history) = self.history.take() else {
            return Err(Error {
                call: "no incremental history is active",
                code: ffi::GhosttyResult_GHOSTTY_NO_VALUE,
            });
        };
        history.reader.bytes = bytes.to_vec();
        history.reader.offset = 0;
        let complete = history.advance(steps)?;
        if !complete {
            self.history = Some(history);
        }
        self.reread = true;
        Ok(())
    }

    fn around(terminal: ffi::GhosttyTerminal) -> Result<Self, Error> {
        Self::around_with_history(terminal, None)
    }
    fn around_with_history(
        terminal: ffi::GhosttyTerminal,
        history: Option<HistoryDecoder>,
    ) -> Result<Self, Error> {
        let mut vt = Vt {
            terminal,
            key_encoder: ptr::null_mut(),
            key_event: ptr::null_mut(),
            mouse_encoder: ptr::null_mut(),
            mouse_event: ptr::null_mut(),
            state: ptr::null_mut(),
            rows: ptr::null_mut(),
            cells: ptr::null_mut(),
            frame: Frame::default(),
            graphemes: vec![0; GRAPHEME_CAPACITY],
            reread: false,
            history,
        };
        check("ghostty_render_state_new", unsafe {
            ffi::ghostty_render_state_new(ptr::null(), &mut vt.state)
        })?;
        check("ghostty_render_state_row_iterator_new", unsafe {
            ffi::ghostty_render_state_row_iterator_new(ptr::null(), &mut vt.rows)
        })?;
        check("ghostty_render_state_row_cells_new", unsafe {
            ffi::ghostty_render_state_row_cells_new(ptr::null(), &mut vt.cells)
        })?;
        Ok(vt)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        unsafe { ffi::ghostty_terminal_vt_write(self.terminal, bytes.as_ptr(), bytes.len()) };
    }

    /// Resizes the grid. The cell size in pixels answers programs that ask
    /// for the window's pixel dimensions.
    pub fn resize(
        &mut self,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> Result<(), Error> {
        check("ghostty_terminal_resize", unsafe {
            ffi::ghostty_terminal_resize(self.terminal, cols, rows, cell_width_px, cell_height_px)
        })
    }

    /// Scrolls the viewport through scrollback by `rows`, negative for up.
    pub fn scroll(&mut self, rows: isize) -> Result<(), Error> {
        let behavior = ffi::GhosttyTerminalScrollViewport {
            tag: ffi::GhosttyTerminalScrollViewportTag_GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA,
            value: ffi::GhosttyTerminalScrollViewportValue { delta: rows },
        };
        check("ghostty_terminal_scroll_viewport", unsafe {
            ffi::ghostty_terminal_scroll_viewport(self.terminal, behavior)
        })
    }

    /// Brings the frame up to date with the terminal, reading only the rows
    /// that changed, and returns it.
    pub fn update(&mut self) -> Result<&Frame, Error> {
        check("ghostty_render_state_update", unsafe {
            ffi::ghostty_render_state_update(self.state, self.terminal)
        })?;
        let cols: u16 = self.get(ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_COLS)?;
        let rows: u16 = self.get(ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_ROWS)?;
        let dirty: ffi::GhosttyRenderStateDirty =
            self.get(ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_DIRTY)?;

        let mut colors: ffi::GhosttyRenderStateColors = unsafe { std::mem::zeroed() };
        colors.size = std::mem::size_of::<ffi::GhosttyRenderStateColors>();
        check("ghostty_render_state_get(colors)", unsafe {
            ffi::ghostty_render_state_get(
                self.state,
                ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_COLORS,
                (&mut colors as *mut ffi::GhosttyRenderStateColors).cast::<c_void>(),
            )
        })?;
        let foreground = Rgb::from(colors.foreground);
        let background = Rgb::from(colors.background);

        let resized = self.frame.cols != cols || self.frame.rows != rows;
        if resized {
            self.frame.cols = cols;
            self.frame.rows = rows;
            self.frame.cells = vec![Cell::default(); usize::from(cols) * usize::from(rows)];
        }
        self.frame.foreground = foreground;
        self.frame.background = background;
        self.frame.cursor_color = if colors.cursor_has_value {
            Rgb::from(colors.cursor)
        } else {
            foreground
        };
        self.frame.dirty_rows.clear();

        let full = resized
            || std::mem::take(&mut self.reread)
            || dirty == ffi::GhosttyRenderStateDirty_GHOSTTY_RENDER_STATE_DIRTY_FULL;
        if full || dirty != ffi::GhosttyRenderStateDirty_GHOSTTY_RENDER_STATE_DIRTY_FALSE {
            self.read_rows(full, foreground, background)?;
            let clean = ffi::GhosttyRenderStateDirty_GHOSTTY_RENDER_STATE_DIRTY_FALSE;
            check("ghostty_render_state_set(dirty)", unsafe {
                ffi::ghostty_render_state_set(
                    self.state,
                    ffi::GhosttyRenderStateOption_GHOSTTY_RENDER_STATE_OPT_DIRTY,
                    (&clean as *const ffi::GhosttyRenderStateDirty).cast::<c_void>(),
                )
            })?;
        }
        self.frame.cursor = self.read_cursor()?;
        Ok(&self.frame)
    }

    pub(crate) fn mark_all_dirty(&mut self) {
        self.reread = true;
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    fn get<T: Copy + Default>(&self, data: ffi::GhosttyRenderStateData) -> Result<T, Error> {
        let mut value = T::default();
        check("ghostty_render_state_get", unsafe {
            ffi::ghostty_render_state_get(self.state, data, (&mut value as *mut T).cast::<c_void>())
        })?;
        Ok(value)
    }

    fn read_cursor(&self) -> Result<Option<Cursor>, Error> {
        let mut cursor: ffi::GhosttyRenderStateCursor = unsafe { std::mem::zeroed() };
        cursor.size = std::mem::size_of::<ffi::GhosttyRenderStateCursor>();
        check("ghostty_render_state_get(cursor)", unsafe {
            ffi::ghostty_render_state_get(
                self.state,
                ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_CURSOR,
                (&mut cursor as *mut ffi::GhosttyRenderStateCursor).cast::<c_void>(),
            )
        })?;
        if !cursor.viewport_has_value || !cursor.visible {
            return Ok(None);
        }
        let shape = match cursor.visual_style {
            ffi::GhosttyCursorStyle_GHOSTTY_CURSOR_STYLE_BAR => CursorShape::Bar,
            ffi::GhosttyCursorStyle_GHOSTTY_CURSOR_STYLE_UNDERLINE => CursorShape::Underline,
            ffi::GhosttyCursorStyle_GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW => CursorShape::HollowBlock,
            _ => CursorShape::Block,
        };
        Ok(Some(Cursor {
            x: cursor.viewport_x,
            y: cursor.viewport_y,
            shape,
            blinking: cursor.blinking,
        }))
    }

    fn read_rows(&mut self, full: bool, foreground: Rgb, background: Rgb) -> Result<(), Error> {
        check("ghostty_render_state_get(row iterator)", unsafe {
            ffi::ghostty_render_state_get(
                self.state,
                ffi::GhosttyRenderStateData_GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                (&mut self.rows as *mut ffi::GhosttyRenderStateRowIterator).cast::<c_void>(),
            )
        })?;
        let mut y: u16 = 0;
        while y < self.frame.rows
            && unsafe { ffi::ghostty_render_state_row_iterator_next(self.rows) }
        {
            let mut row_dirty = full;
            if !row_dirty {
                check("ghostty_render_state_row_get(dirty)", unsafe {
                    ffi::ghostty_render_state_row_get(
                        self.rows,
                        ffi::GhosttyRenderStateRowData_GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY,
                        (&mut row_dirty as *mut bool).cast::<c_void>(),
                    )
                })?;
            }
            if row_dirty {
                self.read_row(y, foreground, background)?;
                self.frame.dirty_rows.push(y);
                let clean = false;
                check("ghostty_render_state_row_set(dirty)", unsafe {
                    ffi::ghostty_render_state_row_set(
                        self.rows,
                        ffi::GhosttyRenderStateRowOption_GHOSTTY_RENDER_STATE_ROW_OPT_DIRTY,
                        (&clean as *const bool).cast::<c_void>(),
                    )
                })?;
            }
            y += 1;
        }
        Ok(())
    }

    fn read_row(&mut self, y: u16, foreground: Rgb, background: Rgb) -> Result<(), Error> {
        check("ghostty_render_state_row_get(cells)", unsafe {
            ffi::ghostty_render_state_row_get(
                self.rows,
                ffi::GhosttyRenderStateRowData_GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                (&mut self.cells as *mut ffi::GhosttyRenderStateRowCells).cast::<c_void>(),
            )
        })?;
        let cols = self.frame.cols;
        let start = usize::from(y) * usize::from(cols);
        let mut x: u16 = 0;
        while x < cols && unsafe { ffi::ghostty_render_state_row_cells_next(self.cells) } {
            let cell = self.read_cell(foreground, background)?;
            let index = start + usize::from(x);
            if cell.text.is_empty() && x > 0 && self.is_spacer_tail()? {
                self.frame.cells[index - 1].wide = true;
            }
            self.frame.cells[index] = cell;
            x += 1;
        }
        for blank in x..cols {
            self.frame.cells[start + usize::from(blank)] = Cell {
                fg: foreground,
                bg: background,
                ..Cell::default()
            };
        }
        Ok(())
    }

    fn cell_get<T>(
        &self,
        data: ffi::GhosttyRenderStateRowCellsData,
        out: &mut T,
    ) -> ffi::GhosttyResult {
        unsafe {
            ffi::ghostty_render_state_row_cells_get(
                self.cells,
                data,
                (out as *mut T).cast::<c_void>(),
            )
        }
    }

    fn read_cell(&mut self, foreground: Rgb, background: Rgb) -> Result<Cell, Error> {
        let mut cell = Cell {
            fg: foreground,
            bg: background,
            ..Cell::default()
        };
        let mut styled = false;
        check(
            "ghostty_render_state_row_cells_get(has styling)",
            self.cell_get(
                ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_HAS_STYLING,
                &mut styled,
            ),
        )?;
        if styled {
            let mut style: ffi::GhosttyStyle = unsafe { std::mem::zeroed() };
            check(
                "ghostty_render_state_row_cells_get(style)",
                self.cell_get(
                    ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
                    &mut style,
                ),
            )?;
            cell.flags = style.flags;
        }
        let mut color = ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 };
        if self.cell_get(
            ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR,
            &mut color,
        ) == ffi::GhosttyResult_GHOSTTY_SUCCESS
        {
            cell.bg = Rgb::from(color);
            cell.has_bg = true;
        }
        if self.cell_get(
            ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR,
            &mut color,
        ) == ffi::GhosttyResult_GHOSTTY_SUCCESS
        {
            cell.fg = Rgb::from(color);
        }
        let mut selected = false;
        check(
            "ghostty_render_state_row_cells_get(selected)",
            self.cell_get(
                ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED,
                &mut selected,
            ),
        )?;
        cell.selected = selected;
        cell.text = self.read_text()?;
        Ok(cell)
    }

    fn read_text(&mut self) -> Result<String, Error> {
        loop {
            let mut buffer = ffi::GhosttyCodepointBuffer {
                ptr: self.graphemes.as_mut_ptr(),
                cap: self.graphemes.len(),
                len: 0,
            };
            let result = self.cell_get(
                ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_BUF,
                &mut buffer,
            );
            if result == ffi::GhosttyResult_GHOSTTY_OUT_OF_SPACE {
                self.graphemes.resize(buffer.len, 0);
                continue;
            }
            check("ghostty_render_state_row_cells_get(graphemes)", result)?;
            return Ok(self.graphemes[..buffer.len]
                .iter()
                .filter_map(|&cp| char::from_u32(cp))
                .collect());
        }
    }

    fn is_spacer_tail(&self) -> Result<bool, Error> {
        let mut raw: ffi::GhosttyCell = 0;
        check(
            "ghostty_render_state_row_cells_get(raw)",
            self.cell_get(
                ffi::GhosttyRenderStateRowCellsData_GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
                &mut raw,
            ),
        )?;
        let mut wide: ffi::GhosttyCellWide = ffi::GhosttyCellWide_GHOSTTY_CELL_WIDE_NARROW;
        check("ghostty_cell_get(wide)", unsafe {
            ffi::ghostty_cell_get(
                raw,
                ffi::GhosttyCellData_GHOSTTY_CELL_DATA_WIDE,
                (&mut wide as *mut ffi::GhosttyCellWide).cast::<c_void>(),
            )
        })?;
        Ok(wide == ffi::GhosttyCellWide_GHOSTTY_CELL_WIDE_SPACER_TAIL)
    }
}

impl Drop for Vt {
    fn drop(&mut self) {
        // The incremental decoder references the terminal until it is freed.
        drop(self.history.take());
        unsafe {
            if !self.mouse_event.is_null() {
                ffi::ghostty_mouse_event_free(self.mouse_event);
            }
            if !self.mouse_encoder.is_null() {
                ffi::ghostty_mouse_encoder_free(self.mouse_encoder);
            }
            if !self.key_event.is_null() {
                ffi::ghostty_key_event_free(self.key_event);
            }
            if !self.key_encoder.is_null() {
                ffi::ghostty_key_encoder_free(self.key_encoder);
            }
            ffi::ghostty_render_state_row_cells_free(self.cells);
            ffi::ghostty_render_state_row_iterator_free(self.rows);
            ffi::ghostty_render_state_free(self.state);
            ffi::ghostty_terminal_free(self.terminal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };

    fn frame_of(vt: &mut Vt) -> Frame {
        vt.update().unwrap().clone()
    }

    #[test]
    fn written_text_lands_in_the_frame_with_its_colors_and_style() {
        let mut vt = Vt::new(20, 4).unwrap();
        vt.write(b"plain \x1b[1;38;2;255;0;0mbold red\x1b[0m");
        let frame = frame_of(&mut vt);
        assert_eq!((frame.cols, frame.rows), (20, 4));
        assert_eq!(frame.row_text(0), "plain bold red");
        let b = frame.cell(6, 0);
        assert_eq!(b.text, "b");
        assert_eq!(b.fg, RED);
        assert_ne!(b.flags & style::BOLD, 0);
        assert_eq!(frame.cell(0, 0).flags & style::BOLD, 0);
        assert_eq!(frame.cursor.map(|c| (c.x, c.y)), Some((14, 0)));
    }

    #[test]
    fn only_rows_that_changed_are_read_again() {
        let mut vt = Vt::new(10, 3).unwrap();
        vt.write(b"one\r\ntwo");
        let first = frame_of(&mut vt);
        assert!(first.dirty_rows.contains(&0) && first.dirty_rows.contains(&1));
        vt.write(b"!");
        let second = frame_of(&mut vt);
        assert_eq!(second.dirty_rows, vec![1]);
        assert_eq!(second.row_text(1), "two!");
        assert_eq!(second.row_text(0), "one");
    }

    #[test]
    fn a_wide_character_marks_its_left_cell_and_leaves_an_empty_tail() {
        let mut vt = Vt::new(10, 2).unwrap();
        vt.write("a界b".as_bytes());
        let frame = frame_of(&mut vt);
        assert!(frame.cell(1, 0).wide);
        assert_eq!(frame.cell(1, 0).text, "界");
        assert_eq!(frame.cell(2, 0).text, "");
        assert_eq!(frame.cell(3, 0).text, "b");
        assert_eq!(frame.row_text(0), "a界b");
    }

    #[test]
    fn a_worker_snapshot_restores_the_same_screen() {
        let mut source = pm_ghostty::Terminal::new(30, 5).unwrap();
        source.write(b"\x1b[32mhello\x1b[0m from the worker\r\nsecond line");
        let snapshot = source.snapshot().unwrap();
        let mut vt = Vt::restore(&snapshot).unwrap();
        let frame = frame_of(&mut vt);
        assert_eq!(frame.row_text(0), "hello from the worker");
        assert_eq!(frame.row_text(1), "second line");
        assert_ne!(
            frame.cell(0, 0).fg,
            frame.foreground,
            "the green survives the snapshot"
        );
    }

    fn snapshot_pages(bytes: &[u8]) -> (usize, Vec<std::ops::Range<usize>>) {
        const ENVELOPE_BYTES: usize = 10;
        const RECORD_HEADER_BYTES: usize = 10;
        const PAGE: u16 = 3;
        const READY: u16 = 5;
        const FINISH: u16 = 6;
        const IMAGE_PAYLOAD: u16 = 9;
        let mut offset = ENVELOPE_BYTES;
        let mut ready = 0;
        let mut start = 0;
        let mut pages = Vec::new();
        while offset < bytes.len() {
            let tag = u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap());
            let length =
                u32::from_le_bytes(bytes[offset + 2..offset + 6].try_into().unwrap()) as usize;
            let end = offset + RECORD_HEADER_BYTES + length;
            if tag == READY {
                ready = end;
                start = end;
            } else if ready != 0 && matches!(tag, PAGE | FINISH | IMAGE_PAYLOAD) {
                let boundary = if tag == PAGE {
                    end + RECORD_HEADER_BYTES
                } else {
                    end
                };
                pages.push(start..boundary);
                start = boundary;
            }
            offset = end;
        }
        assert!(ready > 0);
        (ready, pages)
    }
    #[test]
    fn incremental_history_preserves_live_output_and_matches_full_restore_when_scrolled() {
        let mut source = pm_ghostty::Terminal::new(40, 5).unwrap();
        for line in 0..2000 {
            source.write(format!("history {line:04} 日本語\r\n").as_bytes());
        }
        let bytes = source.snapshot().unwrap();
        let (ready, pages) = snapshot_pages(&bytes);
        assert!(pages.len() > 1);
        let mut vt = Vt::restore_paged(&bytes[..ready], 0).unwrap();
        vt.write(b"LIVE AFTER SNAPSHOT");
        let before = frame_of(&mut vt);
        assert!(before.row_text(4).contains("LIVE AFTER SNAPSHOT"));
        for page in pages {
            vt.append_history(&bytes[page], 1).unwrap();
        }
        let after = frame_of(&mut vt);
        assert_eq!((after.cols, after.rows), (40, 5));
        for row in 0..after.rows {
            assert_eq!(after.row_text(row), before.row_text(row));
        }
        vt.scroll(isize::MIN / 2).unwrap();
        let mut reference = Vt::restore(&bytes).unwrap();
        reference.scroll(isize::MIN / 2).unwrap();
        let expected = frame_of(&mut reference);
        let actual = frame_of(&mut vt);
        assert!(actual.row_text(0).starts_with("history 0000"));
        for row in 0..actual.rows {
            assert_eq!(actual.row_text(row), expected.row_text(row));
        }
        assert!(vt.append_history(&[], 1).is_err());
    }
    #[test]
    fn incremental_snapshots_reject_truncation_and_unconsumed_page_data() {
        let mut source = pm_ghostty::Terminal::new(20, 3).unwrap();
        source.write(b"keep this screen");
        let bytes = source.snapshot().unwrap();
        let (ready, pages) = snapshot_pages(&bytes);
        assert!(Vt::restore_paged(&bytes[..ready - 1], 0).is_err());
        assert!(Vt::restore_paged(&bytes, 0).is_err());
        let mut vt = Vt::restore_paged(&bytes[..ready], 0).unwrap();
        assert!(vt.append_history(&bytes[pages[0].clone()], 0).is_err());
        assert!(frame_of(&mut vt).row_text(0).contains("keep this screen"));
    }
    #[test]
    fn restored_parser_continuation_accepts_a_split_utf8_character() {
        let mut source = pm_ghostty::Terminal::new(20, 3).unwrap();
        source.write(b"before \xe6\x97");
        let bytes = source.snapshot().unwrap();
        let (ready, _) = snapshot_pages(&bytes);
        for mut vt in [
            Vt::restore(&bytes).unwrap(),
            Vt::restore_paged(&bytes[..ready], 0).unwrap(),
        ] {
            vt.write(b"\xa5 after");
            assert_eq!(frame_of(&mut vt).row_text(0), "before 日 after");
        }
    }

    #[test]
    fn resizing_rereads_the_whole_grid() {
        let mut vt = Vt::new(10, 2).unwrap();
        vt.write(b"abc");
        frame_of(&mut vt);
        vt.resize(20, 4, 8, 16).unwrap();
        let frame = frame_of(&mut vt);
        assert_eq!((frame.cols, frame.rows, frame.cells.len()), (20, 4, 80));
        assert_eq!(frame.dirty_rows.len(), 4);
        assert_eq!(frame.row_text(0), "abc");
    }
}
