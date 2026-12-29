//! Crate patch: lets a widget say that its content only moved up or down, so the pixels already on
//! screen are moved and just the rows that are new get painted.

use crate::core::Rectangle;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

/// One frame's claim about one widget. Positions are logical.
#[derive(Debug, Clone)]
pub struct Hint {
    /// The widget's bounds. Everything it draws is in layers with exactly these bounds.
    pub region: Rectangle,
    /// How far the content moved up (negative: down). A whole number of physical pixels.
    pub dy: f32,
    /// What still has to be painted: the parts that are not moved copies of the last frame.
    pub dirty: Vec<Rectangle>,
}

static HINTS: Mutex<Vec<Hint>> = Mutex::new(Vec::new());
static SCALE: AtomicU32 = AtomicU32::new(0);

/// Physical pixels per logical one, as last presented.
pub fn scale() -> f32 {
    match SCALE.load(Ordering::Relaxed) {
        0 => 1.0,
        bits => f32::from_bits(bits),
    }
}

pub fn set_scale(scale: f32) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

static FRAME: AtomicU64 = AtomicU64::new(0);

/// Counts the frames handed to the window. Draws with the same count are drafts of one frame.
pub fn frame() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Call while drawing: what `region` claims about the frame being drawn, replacing any claim made
/// by an earlier draft.
pub fn set(region: Rectangle, hint: Option<Hint>) {
    if let Ok(mut hints) = HINTS.lock() {
        hints.retain(|h| h.region != region);
        hints.extend(hint);
    }
}

pub(crate) fn take() -> Vec<Hint> {
    FRAME.fetch_add(1, Ordering::Relaxed);
    HINTS.lock().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default()
}

/// Moves the pixels of `region` (physical: left, top, right, bottom) up by `by` rows.
pub(crate) fn shift(pixels: &mut [u32], width: usize, region: [usize; 4], by: isize) {
    let [left, top, right, bottom] = region;
    let distance = by.unsigned_abs();
    if left >= right || distance >= bottom.saturating_sub(top) {
        return;
    }
    let mut copy = |to: usize| {
        let from = to.wrapping_add_signed(by);
        pixels.copy_within(from * width + left..from * width + right, to * width + left);
    };
    if by > 0 {
        (top..bottom - distance).for_each(&mut copy);
    } else {
        (top + distance..bottom).rev().for_each(&mut copy);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shifting_moves_rows_inside_the_region_only() {
        let frame: Vec<u32> = (0..20).collect(); // 4 wide, 5 high
        let mut up = frame.clone();
        super::shift(&mut up, 4, [1, 1, 3, 5], 2);
        assert_eq!(up, [0, 1, 2, 3, 4, 13, 14, 7, 8, 17, 18, 11, 12, 13, 14, 15, 16, 17, 18, 19]);
        let mut down = frame.clone();
        super::shift(&mut down, 4, [1, 1, 3, 5], -2);
        assert_eq!(down, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 5, 6, 15, 16, 9, 10, 19]);
    }
}
