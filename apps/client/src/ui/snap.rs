//! The window's display scale, for placing images and SVG on physical
//! pixels as the browser paints them rather than resampling them.

use std::sync::atomic::{AtomicU32, Ordering};

static SCALE: AtomicU32 = AtomicU32::new(f32::to_bits(1.0));

/// Records the window's display scale for snapping.
pub fn set_scale(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        SCALE.store(scale.to_bits(), Ordering::Relaxed);
    }
}

pub fn current_scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// The logical offset that moves `x` onto the nearest physical pixel.
pub fn offset(x: f32, scale: f32) -> f32 {
    (x * scale + 0.001).round() / scale - x
}

#[cfg(test)]
mod tests {
    use super::offset;

    #[test]
    fn a_half_pixel_snaps_down_at_one_x_and_stays_put_at_two_x() {
        assert_eq!(offset(49.5, 1.0), 0.5);
        assert_eq!(offset(49.5, 2.0), 0.0);
        assert!((offset(49.25, 2.0) - 0.25).abs() < 1e-5);
    }
}
