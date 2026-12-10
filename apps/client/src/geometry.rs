use iced::Rectangle;

pub const FONT_POINTS: f32 = 13.0;
pub const PADDING_POINTS: f32 = 4.0;
pub const MIN_COLS: u16 = 2;
pub const MIN_ROWS: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub cols: u16,
    pub rows: u16,
    pub scale: f32,
    pub font_px: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub padding: f32,
}

/// Whole cells that fit `length`. The cell size is an `f32` while the browser
/// divides in doubles, so a length that is an exact multiple must not lose a
/// cell to rounding and claim a smaller grid than the dashboard.
fn grid_count(length: f32, cell: f32) -> u16 {
    const EXACT_MULTIPLE_SLACK: f64 = 1e-4;
    ((f64::from(length) / f64::from(cell)) + EXACT_MULTIPLE_SLACK)
        .floor()
        .max(0.0) as u16
}

impl Fit {
    pub fn measured(
        bounds: Rectangle,
        scale: f32,
        cell_width: f32,
        cell_height: f32,
        font_points: f32,
    ) -> Option<Self> {
        if !scale.is_finite()
            || scale <= 0.0
            || !cell_width.is_finite()
            || cell_width <= 0.0
            || !cell_height.is_finite()
            || cell_height <= 0.0
        {
            return None;
        }
        let x = (bounds.x.max(0.0) * scale).round() as u32;
        let y = (bounds.y.max(0.0) * scale).round() as u32;
        let width = ((bounds.x + bounds.width).max(0.0) * scale).round() as u32;
        let height = ((bounds.y + bounds.height).max(0.0) * scale).round() as u32;
        let width = width.saturating_sub(x);
        let height = height.saturating_sub(y);
        let padding = (PADDING_POINTS * scale).round();
        let cols = grid_count(width as f32 - padding * 2.0, cell_width);
        let rows = grid_count(height as f32 - padding * 2.0, cell_height);
        if cols < MIN_COLS || rows < MIN_ROWS {
            return None;
        }
        Some(Self {
            x,
            y,
            width,
            height,
            cols,
            rows,
            scale,
            font_px: font_points * scale,
            cell_width,
            cell_height,
            padding,
        })
    }
    pub fn same_grid(&self, other: &Self) -> bool {
        self.cols == other.cols && self.rows == other.rows && self.font_px == other.font_px
    }
    pub fn viewport(&self) -> [f32; 4] {
        [
            self.x as f32,
            self.y as f32,
            self.width as f32,
            self.height as f32,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_exact_multiple_of_the_fractional_advance_keeps_its_last_cell() {
        assert_eq!(super::grid_count(780.0, 7.8), 100);
        assert_eq!(super::grid_count(779.9, 7.8), 99);
        assert_eq!(super::grid_count(714.0, 18.0), 39);
    }

    #[test]
    fn fits_the_actual_physical_content_area_at_fractional_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5] {
            let fit = Fit::measured(
                Rectangle {
                    x: 345.5,
                    y: 82.5,
                    width: 801.25,
                    height: 599.75,
                },
                scale,
                7.8 * scale,
                17.0 * scale,
                FONT_POINTS,
            )
            .unwrap();
            assert!(f32::from(fit.cols) * fit.cell_width + fit.padding * 2.0 <= fit.width as f32);
            assert!(f32::from(fit.rows) * fit.cell_height + fit.padding * 2.0 <= fit.height as f32);
            assert!(
                (f32::from(fit.cols) + 1.0) * fit.cell_width + fit.padding * 2.0 > fit.width as f32
            );
            assert!(
                (f32::from(fit.rows) + 1.0) * fit.cell_height + fit.padding * 2.0
                    > fit.height as f32
            );
        }
    }
    #[test]
    fn adjacent_panes_share_the_same_rounded_edge() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let left = Fit::measured(
                Rectangle {
                    x: 345.0,
                    y: 80.0,
                    width: 410.5,
                    height: 500.0,
                },
                scale,
                8.0 * scale,
                18.0 * scale,
                FONT_POINTS,
            )
            .unwrap();
            let right = Fit::measured(
                Rectangle {
                    x: 755.5,
                    y: 80.0,
                    width: 410.5,
                    height: 500.0,
                },
                scale,
                8.0 * scale,
                18.0 * scale,
                FONT_POINTS,
            )
            .unwrap();
            assert_eq!(left.x + left.width, right.x);
        }
    }
    #[test]
    fn a_small_or_hidden_pane_never_claims_a_fallback_grid() {
        for size in [0.0, 1.0, 10.0] {
            assert!(Fit::measured(
                Rectangle::with_size(iced::Size::new(size, size)),
                2.0,
                16.0,
                36.0,
                FONT_POINTS
            )
            .is_none());
        }
    }
    #[test]
    fn subcell_resizing_does_not_generate_repeated_pty_resizes() {
        let a = Fit::measured(
            Rectangle::with_size(iced::Size::new(800.0, 600.0)),
            1.0,
            8.0,
            18.0,
            FONT_POINTS,
        )
        .unwrap();
        let b = Fit::measured(
            Rectangle::with_size(iced::Size::new(801.0, 601.0)),
            1.0,
            8.0,
            18.0,
            FONT_POINTS,
        )
        .unwrap();
        assert!(a.same_grid(&b));
    }
}
