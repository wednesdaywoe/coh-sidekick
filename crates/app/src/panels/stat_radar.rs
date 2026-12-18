//! The dashboard's radar shape: every stat of a like-for-like panel as one vertex against the
//! panel's shared cap (the stat-radar plan).
//!
//! The grammar is pr-radar's ([`crate::panels::detailed_totals`]'s sibling in
//! [`crate::paragon_radios`]): an SVG polygon over rings and axis lines, an `aria-label`
//! carrying the value summary so a Graphs-mode radar hides its numbers exactly the way bars
//! do. The scale is the Detailed Totals rule — each axis is the stat's percent of the shared
//! cap, the dashed outer ring IS the cap, a past-cap value clamps at the ring with the rows'
//! dotted at-cap mark (the soft cap is a threshold, the number keeps climbing), and a negative
//! value pins at the centre hollow rather than claiming ground it does not have.
//!
//! Geometry lives apart from drawing in [`radar_points`] so the ring-landing, clamping and
//! even-spacing rules are unit-testable without a renderer. Vertices drive the shell's
//! [`StatHover`] card like the rows do — native `title` is not the vehicle: dioxus-html's
//! `<title>` element is HTML-namespace only, and the `title` ATTRIBUTE on an SVG node does not
//! reliably raise a native tooltip cross-browser, so the aria summary is what a non-hover
//! reader gets either way.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::panels::stats::StatHover;
use dioxus::prelude::*;

/// One vertex of the radar polygon, in viewBox units.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RadarPoint {
    pub x: f64,
    pub y: f64,
    /// The share of the radius the vertex is drawn at: the stat's percent of the shared cap,
    /// clamped to `0.0..=1.0`.
    pub share: f64,
    /// The stat read negative: pinned at the centre, drawn hollow.
    pub negative: bool,
}

/// Where each of `shares.len()` axes puts its vertex: axis `i` at angle `TAU·i/n − π/2`, so the
/// first axis stands at 12 o'clock and the axes step clockwise from it, and the vertex sits at
/// `radius·share` along that angle from `(cx, cy)` — the share clamped to `0.0..=1.0`, a
/// negative share pinned at the centre.
pub fn radar_points(shares: &[f64], cx: f64, cy: f64, radius: f64) -> Vec<RadarPoint> {
    let count = shares.len();
    shares
        .iter()
        .enumerate()
        .map(|(i, &share)| {
            let negative = share < 0.0;
            let share = share.clamp(0.0, 1.0);
            let angle = TAU * i as f64 / count as f64 - FRAC_PI_2;
            let (x, y) = if negative {
                (cx, cy)
            } else {
                (
                    cx + radius * share * angle.cos(),
                    cy + radius * share * angle.sin(),
                )
            };
            RadarPoint {
                x,
                y,
                share,
                negative,
            }
        })
        .collect()
}

/// The polygon's `points` attribute: one `x,y` pair per vertex, pr-radar's formatting.
pub fn polygon_points(points: &[RadarPoint]) -> String {
    points
        .iter()
        .map(|point| format!("{:.1},{:.1}", point.x, point.y))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One stat on the radar: enough to place its vertex, label it, and carry its cues. Built by
/// the StatGroup that resolved the panel; the gate ([`radar_ok`](super::dashboards::radar_ok))
/// has already said every stat shares one family, one format and one cap.
#[derive(Clone, PartialEq, Debug)]
pub struct RadarStat {
    pub id: &'static str,
    pub label: &'static str,
    /// The row's formatted number — the aria summary's value, and the Both mode's label line.
    pub value_text: String,
    /// The stat's percent of the shared cap, UNCLAMPED: negative pins at the centre, past-cap
    /// clamps at the ring — the geometry's rules, not the caller's.
    pub share: f64,
    pub at_cap: bool,
    /// The family hue token (`var(--stat-*)`), the rows' own colour vocabulary.
    pub hue: &'static str,
}

/// The chart's drawing constants, in viewBox units. The label ring sits 18 units past the cap
/// ring so the longest registry labels ("Negative", "Psionic") clear it at every axis count the
/// gate admits (3..=11), and the box is tall enough for Both mode's second line at the bottom
/// axis.
const VIEW_W: f64 = 320.0;
const VIEW_H: f64 = 252.0;
const CX: f64 = 160.0;
const CY: f64 = 122.0;
const RADIUS: f64 = 84.0;
const LABEL_RADIUS: f64 = 102.0;

/// The radar body of a gated panel in Graphs or Both mode. Read-only in v1: rows remain the
/// track gesture, and the vertices carry the hover card (mouse-only, as the rows are — a tap
/// fires no leave until the next tap elsewhere, which would leave the card standing over the
/// phone's dashboard). The card is read from context rather than passed as a prop because
/// `StatHover` wraps a `Signal`, and component props must be `PartialEq`.
#[component]
pub fn StatRadar(
    stats: Vec<RadarStat>,
    /// The panel's shared cap in the panel's own unit ("45%"), for the caption that names what
    /// the dashed ring is — a screenshot of the chart explains its own scale.
    cap_text: String,
    /// Both mode: every axis label carries the stat's value under its name.
    show_values: bool,
) -> Element {
    // Absent in a popped-out window, which has no host to draw the card; the aria summary
    // carries the values either way.
    let hover = try_use_context::<StatHover>();
    let shares: Vec<f64> = stats.iter().map(|stat| stat.share).collect();
    let points = radar_points(&shares, CX, CY, RADIUS);
    let ring =
        |share: f64| polygon_points(&radar_points(&vec![share; stats.len()], CX, CY, RADIUS));
    // One family across the whole panel (the gate's first condition), so one hue colours the
    // shape, the dots and the Both-mode values together.
    let hue = stats.first().map_or("var(--stat-neutral)", |stat| stat.hue);
    // The value summary in pr-radar's grammar: in Graphs mode the numbers are hidden behind
    // the shape exactly as bars hide them, and this is what carries them.
    let summary = stats
        .iter()
        .map(|stat| format!("{} {}", stat.label, stat.value_text))
        .collect::<Vec<_>>()
        .join(", ");

    rsx! {
        div {
            class: "stat-radar",
            style: "--stat-hue: {hue};",
            svg {
                class: "stat-radar__svg",
                view_box: "0 0 {VIEW_W:.0} {VIEW_H:.0}",
                role: "img",
                "aria-label": "{summary}",
                // The rings step 25% of the cap; the outer ring IS the cap, dashed — the one
                // mark that says "this ring is a number the game states", not a gridline.
                for share in [0.25_f64, 0.5, 0.75] {
                    polygon { class: "stat-radar__ring", points: "{ring(share)}" }
                }
                polygon {
                    class: "stat-radar__ring stat-radar__ring--cap",
                    points: "{ring(1.0)}",
                }
                for point in points.iter() {
                    line {
                        class: "stat-radar__axis",
                        x1: "{CX}",
                        y1: "{CY}",
                        x2: "{point.x:.1}",
                        y2: "{point.y:.1}",
                    }
                }
                polygon {
                    class: "stat-radar__shape",
                    points: "{polygon_points(&points)}",
                }
                for (stat, point) in stats.iter().zip(points.iter()) {
                    {
                        // The closures capture only what outlives the render: the id is
                        // 'static, the point and the hover handle are Copy.
                        let stat_id = stat.id;
                        rsx! {
                            g {
                                key: "{stat_id}",
                                onpointerenter: move |evt: PointerEvent| {
                                    if let Some(hover) = hover.filter(|_| evt.pointer_type() == "mouse") {
                                        hover.enter(stat_id, &evt);
                                    }
                                },
                                onpointerleave: move |_| {
                                    if let Some(hover) = hover {
                                        hover.leave();
                                    }
                                },
                                // An invisible disc wide enough to hit: the 4-unit dot alone
                                // is a target only for a very steady mouse.
                                circle {
                                    class: "stat-radar__hit",
                                    cx: "{point.x:.1}",
                                    cy: "{point.y:.1}",
                                    r: "9",
                                }
                                circle {
                                    class: if point.negative {
                                        "stat-radar__dot stat-radar__dot--hollow"
                                    } else {
                                        "stat-radar__dot"
                                    },
                                    cx: "{point.x:.1}",
                                    cy: "{point.y:.1}",
                                    r: "4",
                                }
                                // The at-cap mark, in the rows' own dotted vocabulary: a
                                // dashed ring around the vertex that landed ON the cap ring —
                                // clamped there, the number keeps climbing past it.
                                if stat.at_cap {
                                    circle {
                                        class: "stat-radar__dot-cap",
                                        cx: "{point.x:.1}",
                                        cy: "{point.y:.1}",
                                        r: "7.5",
                                    }
                                }
                            }
                        }
                    }
                }
                for (i, stat) in stats.iter().enumerate() {
                    {
                        // The label sits on its own ring at the axis angle, wherever the
                        // vertex landed: a clamped or pinned vertex still names its axis.
                        let angle = TAU * i as f64 / stats.len() as f64 - FRAC_PI_2;
                        let x = CX + LABEL_RADIUS * angle.cos();
                        let y = CY + LABEL_RADIUS * angle.sin();
                        let anchor = if angle.cos() > 0.25 {
                            "start"
                        } else if angle.cos() < -0.25 {
                            "end"
                        } else {
                            "middle"
                        };
                        // Baseline nudges: side labels centre on the ring point, the top ones
                        // clear the chart above it, the bottom ones below — and in Both mode
                        // the value hangs under the name on the same rule.
                        let dy = if angle.sin() < -0.7 {
                            -6.0
                        } else if angle.sin() > 0.7 {
                            10.0
                        } else {
                            3.5
                        };
                        rsx! {
                            g {
                                key: "{stat.id}-label",
                                text {
                                    class: "stat-radar__label",
                                    x: "{x:.1}",
                                    y: "{y + dy:.1}",
                                    text_anchor: "{anchor}",
                                    "{stat.label}"
                                }
                                if show_values {
                                    text {
                                        class: "stat-radar__value",
                                        x: "{x:.1}",
                                        y: "{y + dy + 11.0:.1}",
                                        text_anchor: "{anchor}",
                                        "{stat.value_text}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            p {
                class: "stat-radar__caption",
                "rings step 25% of cap · dashed outer ring = cap {cap_text}",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dist(point: &RadarPoint, cx: f64, cy: f64) -> f64 {
        ((point.x - cx).powi(2) + (point.y - cy).powi(2)).sqrt()
    }

    #[test]
    fn radar_points_lands_each_share_on_its_ring() {
        // The chart's whole scale claim: share 1.0 lands ON the cap ring, 0.5 halfway in.
        let points = radar_points(&[1.0, 0.5, 0.25], 100.0, 100.0, 50.0);
        assert!((dist(&points[0], 100.0, 100.0) - 50.0).abs() < 1e-9);
        assert!((dist(&points[1], 100.0, 100.0) - 25.0).abs() < 1e-9);
        assert!((dist(&points[2], 100.0, 100.0) - 12.5).abs() < 1e-9);
        assert!((points[0].share - 1.0).abs() < 1e-9);
        assert!(!points[0].negative);
    }

    #[test]
    fn radar_points_clamps_past_the_ring_and_pins_negatives() {
        let points = radar_points(&[1.4, -0.3], 100.0, 100.0, 50.0);
        // Past the cap: clamped AT the ring — the soft cap is a threshold, the number keeps
        // climbing, the vertex does not.
        assert!((dist(&points[0], 100.0, 100.0) - 50.0).abs() < 1e-9);
        assert!((points[0].share - 1.0).abs() < 1e-9);
        // Negative: pinned at the centre, hollow-marked, share floored at zero.
        assert!(points[1].negative);
        assert_eq!(points[1].share, 0.0);
        assert_eq!(points[1].x, 100.0);
        assert_eq!(points[1].y, 100.0);
    }

    #[test]
    fn radar_points_spaces_axes_evenly_from_twelve_oclock() {
        // First axis at 12 o'clock, then clockwise quarters — the even-spacing rule a reader
        // compares one stat against the next by.
        let points = radar_points(&[1.0; 4], 100.0, 100.0, 50.0);
        assert!((points[0].x - 100.0).abs() < 1e-9);
        assert!((points[0].y - 50.0).abs() < 1e-9);
        assert!((points[1].x - 150.0).abs() < 1e-9);
        assert!((points[1].y - 100.0).abs() < 1e-9);
        assert!((points[2].x - 100.0).abs() < 1e-9);
        assert!((points[2].y - 150.0).abs() < 1e-9);
        assert!((points[3].x - 50.0).abs() < 1e-9);
        assert!((points[3].y - 100.0).abs() < 1e-9);
    }

    #[test]
    fn polygon_points_formats_one_pair_per_vertex() {
        let points = radar_points(&[1.0, 1.0], 0.0, 0.0, 10.0);
        // Axis 0 at 12 o'clock: (0, −10). Axis 1 of two at 180°: straight down, (0, +10).
        assert_eq!(polygon_points(&points), "0.0,-10.0 0.0,10.0");
    }

    #[test]
    fn radar_points_over_no_axes_and_one_are_no_panic() {
        // The gate refuses panels under three stats, but the geometry is pure: an empty
        // roster must not divide by zero, and a single axis — a line, not a shape — still
        // stands at 12 o'clock rather than at an invented angle.
        assert!(radar_points(&[], 100.0, 100.0, 50.0).is_empty());
        let point = radar_points(&[0.5], 100.0, 100.0, 50.0)[0];
        assert!((point.x - 100.0).abs() < 1e-9);
        assert!((point.y - 75.0).abs() < 1e-9);
    }
}
