//! The head-and-shoulders part of a vault portrait. The vault draws each character full length on
//! a see-through background, so the figure's outline says where the head is.

use serde::{Deserialize, Serialize};

/// Width over height of the frame, so every portrait box can share one shape.
pub const FRAME_ASPECT: f64 = 0.8;

/// A box on the picture, in ten-thousandths of its width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortraitFrame {
    pub left: u16,
    pub top: u16,
    pub width: u16,
    pub height: u16,
}

/// `opaque` is the picture shrunk to square cells, `columns` wide, read row by row. The frame
/// runs from just above the head to the chest (a third of the figure's height), centred on the
/// head. None when the picture is too empty to hold a figure.
pub fn portrait_frame(opaque: &[bool], columns: usize) -> Option<PortraitFrame> {
    if columns == 0 || !opaque.len().is_multiple_of(columns) {
        return None;
    }
    let rows = opaque.len() / columns;
    let filled = |row: usize| opaque[row * columns..(row + 1) * columns].contains(&true);
    let first = (0..rows).find(|&row| filled(row))?;
    let last = (0..rows).rev().find(|&row| filled(row))?;
    let figure = (last - first + 1) as f64;
    if figure < rows as f64 * 0.1 {
        return None;
    }

    let head_rows = first..first + (figure * 0.12).ceil() as usize;
    let (sum, count) = head_rows
        .flat_map(|row| (0..columns).filter(move |&column| opaque[row * columns + column]))
        .fold((0.0, 0.0), |(sum, count), column| {
            (sum + column as f64 + 0.5, count + 1.0)
        });
    let centre = sum / count;

    let (width, height) = (columns as f64, rows as f64);
    let frame_height = (figure * 0.34).min(height);
    let frame_width = (frame_height * FRAME_ASPECT).min(width);
    let top = (first as f64 - figure * 0.04).clamp(0.0, height - frame_height);
    let left = (centre - frame_width / 2.0).clamp(0.0, width - frame_width);
    let share = |part: f64, whole: f64| (part / whole * 10_000.0).round() as u16;
    Some(PortraitFrame {
        left: share(left, width),
        top: share(top, height),
        width: share(frame_width, width),
        height: share(frame_height, height),
    })
}
