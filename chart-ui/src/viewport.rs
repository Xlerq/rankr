#![cfg(any(target_arch = "wasm32", test))]

use std::ops::Range;

// Match the plot area of the server-rendered SVG, excluding both axis margins.
pub(crate) const LEFT_PERCENT: f64 = 6.0;
pub(crate) const WIDTH_PERCENT: f64 = 88.0;

#[derive(Clone, Copy)]
pub(crate) struct Viewport {
    pub start: usize,
    pub len: usize,
}

impl Viewport {
    pub fn all(count: usize) -> Self {
        Self {
            start: 0,
            len: count,
        }
    }

    pub fn indices(self) -> Range<usize> {
        self.start..self.start + self.len
    }

    pub fn x(self, index: usize) -> f64 {
        LEFT_PERCENT + (index as f64 - self.start as f64 + 0.5) / self.len as f64 * WIDTH_PERCENT
    }

    pub fn at(self, fraction: f64) -> usize {
        self.start + ((fraction.clamp(0.0, 1.0) * self.len as f64) as usize).min(self.len - 1)
    }

    pub fn pan(self, count: usize, delta: f64) -> Self {
        Self::bounded(count, self.start as f64 + delta, self.len)
    }

    pub fn zoom(self, count: usize, factor: f64, anchor: f64) -> Self {
        let len = ((self.len as f64 * factor).round() as usize).clamp(1, count);
        // Keep the date under the pointer fixed as the visible span changes.
        let start = self.start as f64 + anchor * (self.len as f64 - len as f64);
        Self::bounded(count, start, len)
    }

    fn bounded(count: usize, start: f64, len: usize) -> Self {
        Self {
            start: (start.round() as usize).min(count - len),
            len,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_and_pan_keep_the_selected_session_inside_the_archive() {
        let all = Viewport::all(100);
        let zoomed = all.zoom(100, 0.25, 1.0);
        assert_eq!(zoomed.indices(), 75..100);
        assert_eq!(zoomed.at(1.0), 99);
        assert_eq!(zoomed.pan(100, -90.0).indices(), 0..25);
        assert_eq!(zoomed.pan(100, 90.0).indices(), 75..100);
        assert!(all.x(99) < 94.0);
    }
}
