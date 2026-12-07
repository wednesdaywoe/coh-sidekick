//! The head-and-shoulders frame follows the figure: above the head, down to the chest, centred
//! on the head even when the character holds something out to one side.

use paragon_radios::{portrait_frame, FRAME_ASPECT};

const COLUMNS: usize = 100;
const ROWS: usize = 200;

/// A head, a body and a shield held out to the right, `height` cells tall from `top`.
fn figure(head_x: f64, top: f64, height: f64) -> Vec<bool> {
    let mut cells = vec![false; COLUMNS * ROWS];
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let (x, y) = (column as f64 + 0.5, row as f64 + 0.5);
            let head = height * 0.06;
            let in_head = (x - head_x).powi(2) + (y - top - head).powi(2) <= head * head;
            let in_body =
                (x - head_x).abs() <= height * 0.12 && y > top + 2.0 * head && y <= top + height;
            let in_shield = x > head_x + height * 0.12
                && x <= head_x + height * 0.4
                && (y - top - height * 0.45).abs() <= height * 0.15;
            cells[row * COLUMNS + column] = in_head || in_body || in_shield;
        }
    }
    cells
}

#[test]
fn the_frame_runs_from_above_the_head_to_the_chest() {
    for (head_x, top, height) in [(50.0, 20.0, 170.0), (35.0, 100.0, 85.0), (62.0, 4.0, 120.0)] {
        let frame = portrait_frame(&figure(head_x, top, height), COLUMNS).expect("a figure");
        let cells = |share: u16, whole: usize| f64::from(share) / 10_000.0 * whole as f64;
        let (left, upper) = (cells(frame.left, COLUMNS), cells(frame.top, ROWS));
        let (width, tall) = (cells(frame.width, COLUMNS), cells(frame.height, ROWS));
        let case = format!("head at {head_x}, top {top}, height {height}: {frame:?}");

        assert!(
            upper <= top && upper >= top - height * 0.06,
            "starts just above the head, {case}"
        );
        let chest = top + height * 0.3;
        assert!(
            (upper + tall - chest).abs() <= 1.5,
            "ends at the chest, {case}"
        );
        assert!(
            (left + width / 2.0 - head_x).abs() <= 1.0,
            "centred on the head, {case}"
        );
        assert!(
            (width / tall - FRAME_ASPECT).abs() <= 0.02,
            "one shape for every frame, {case}"
        );
    }
}

#[test]
fn an_empty_picture_has_no_frame() {
    assert_eq!(portrait_frame(&vec![false; COLUMNS * ROWS], COLUMNS), None);
    assert_eq!(portrait_frame(&[], COLUMNS), None);
}
