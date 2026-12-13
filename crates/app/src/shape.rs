//! The shape card (info-panel-revamp-6): the power's own radius and arc drawn against the
//! standard ladder, the applicable one highlighted, so a reader sees where their pick stands
//! among the shapes the game actually uses.
//!
//! A collapsible subsection of the Reach block, not a popup (owner review, 2026-12-13): the
//! reader wants it open WHILE they modify the power or toggle buffs to watch the drawing
//! change, and a popup anchored to a click closes under the pointer. Its fold is the card's
//! own persisted one ([`crate::info_fold_store`]), so opening it once keeps it open across
//! power switches.
//!
//! The reach composite (owner review, 2026-12-13): radius and arc are flat tiers — no
//! enhancement, slot or buff moves them, the registry gives them no aspect — so the one Reach
//! number that answers a toggle is `range`. The drawing composites the power's reach at its
//! base and at the value the build has (slotting and the build's +Range folded in), the same
//! two ends the Reach tile states: a cone's fan at real length with the base rim outlined
//! over the accent fill, a sphere's blast ring plus a range bar. Where nothing moved the two
//! ends coincide and the mark reads as one block — the DamageBar's honest picture.
//!
//! The ladders are the census, not invented: radii [15, 25, 35] are the three the sketch named
//! and the most-slotted AoE sizes in the dataset; the cone ladder is the five arcs the cone
//! census carries, in degrees. A power off the ladder gets its own ring or fan in the accent
//! colour, drawn to the same scale — the ladder is the reference, never a cap.

use dioxus::prelude::*;

/// The standard radii, in feet, drawn as concentric rings.
const RADIUS_LADDER: [f64; 3] = [15.0, 25.0, 35.0];
/// The standard cone arcs, in degrees, drawn as nested fans.
const ARC_LADDER: [f64; 5] = [30.0, 45.0, 90.0, 120.0, 180.0];

/// The power's shape numbers the Reach block hands the diagram.
#[derive(Clone, Copy, PartialEq)]
pub struct ShapeNumbers {
    pub radius: Option<f64>,
    pub arc: Option<f64>,
    /// The `range` row's `(base, final)` in feet — the original reach and the value this
    /// build has. `None` where the power states no range (a melee attack, a self-centred
    /// cone), which leaves the cone's fan at its radius and the sphere no bar.
    pub range: Option<(f64, f64)>,
}

impl ShapeNumbers {
    /// `Some` exactly when the power states a radius or an arc — when a diagram has something
    /// to draw. A single-target power states neither and gets no subsection.
    pub fn of(radius: Option<f64>, arc: Option<f64>, range: Option<(f64, f64)>) -> Option<Self> {
        (radius.is_some() || arc.is_some()).then_some(Self { radius, arc, range })
    }

    /// The reach the cone's fan is drawn at: the range row where the power states one — the
    /// reach slotting and +Range move — else its radius, flat. `(0, 0)` when it states neither.
    fn cone_reach(&self) -> (f64, f64) {
        self.range
            .unwrap_or_else(|| (self.radius.unwrap_or(0.0), self.radius.unwrap_or(0.0)))
    }
}

/// The Reach block's shape subsection: the foldable heading over the diagram, folded with the
/// card's own persisted fold so it stays open across power switches while the reader toggles.
///
/// The heading is the card's [`InfoHeading`], not a heading of its own: the fold grammar —
/// caret, button semantics, keyboard — is the app's one mark for a foldable section, and the
/// diagram hangs under it exactly as rows hang under a block heading.
#[component]
pub fn ShapeSubsection(
    shape: ShapeNumbers,
    fold: Option<crate::info_fold_store::InfoFold>,
) -> Element {
    let folded = fold.as_ref().is_some_and(|f| f.folded());
    rsx! {
        div { class: "shape-subsection",
            crate::panels::info::InfoHeading { title: "Shape".to_string(), fold }
            if !folded {
                ShapeDiagram { shape }
                div { class: "shape-subsection__caption", "{caption(&shape)}" }
            }
        }
    }
}

/// One line stating the power's own numbers under the drawing, so the diagram always has a
/// textual anchor for what the accent marks — including the base reach, which the drawing
/// composites but cannot label at every scale.
fn caption(shape: &ShapeNumbers) -> String {
    if let Some(arc) = shape.arc {
        let (base, final_) = shape.cone_reach();
        if final_ > 0.5 {
            let moved = (base - final_).abs() > 0.5;
            return format!(
                "{}° arc · {} ft reach{}",
                arc.round(),
                final_.round(),
                if moved {
                    format!(" (base {})", base.round())
                } else {
                    String::new()
                },
            );
        }
        return format!("{}° arc", arc.round());
    }
    let Some(radius) = shape.radius else {
        return String::new();
    };
    match shape.range {
        Some((base, final_)) => {
            let moved = (base - final_).abs() > 0.5;
            format!(
                "{} ft radius · {} ft range{}",
                radius.round(),
                final_.round(),
                if moved {
                    format!(" (base {})", base.round())
                } else {
                    String::new()
                },
            )
        }
        None => format!("{} ft radius", radius.round()),
    }
}

/// The drawing: a circle power's radius against concentric standard rings plus its range bar,
/// a cone power's arc against nested standard fans at its real reach. The power's own ring or
/// fan carries the accent; a ladder mark it coincides with is highlighted in place.
#[component]
fn ShapeDiagram(shape: ShapeNumbers) -> Element {
    if let Some(arc) = shape.arc {
        let (base, final_) = shape.cone_reach();
        return rsx! { ConeDiagram { arc, reach_base: base, reach_final: final_ } };
    }
    let radius = shape.radius.unwrap_or(0.0);
    let scale_max = RADIUS_LADDER[RADIUS_LADDER.len() - 1].max(radius) * 1.12;
    let per_ft = 82.0 / scale_max;
    // The range bar widens the box; without a range the diagram stays the rings alone.
    let has_range = shape.range.is_some();
    let height = if has_range { 214.0 } else { 190.0 };
    rsx! {
        svg { class: "shape-diagram", view_box: "0 0 240 {height:.0}", "aria-hidden": "true",
            for value in RADIUS_LADDER {
                {
                    let r = value * per_ft;
                    let own = (radius - value).abs() < 0.5;
                    rsx! {
                        circle {
                            cx: "120", cy: "95", r: "{r:.1}",
                            class: if own { "shape-ring is-own" } else { "shape-ring" },
                        }
                        text { x: "122", y: "{95.0 - r - 3.0:.1}", class: if own { "shape-label is-own" } else { "shape-label" }, "{value:.0}" }
                    }
                }
            }
            if !RADIUS_LADDER.iter().any(|value| (radius - value).abs() < 0.5) {
                // Off the ladder: the power's own ring, drawn to the same scale.
                {
                    let r = radius * per_ft;
                    rsx! {
                        circle { cx: "120", cy: "95", r: "{r:.1}", class: "shape-ring is-own" }
                        text { x: "122", y: "{95.0 - r - 3.0:.1}", class: "shape-label is-own", "{radius:.0}" }
                    }
                }
            }
            if let Some((base, final_)) = shape.range {
                RangeBar { base, final_ }
            }
        }
    }
}

/// A cone's fans: the apex at the top, the standard arcs nested at one reach, the power's own
/// arc filled. The fan's LENGTH is the power's reach — the range row where it states one, else
/// its radius — scaled so the widest of the two composited ends sits at the ladder rim: the
/// accent fill is the reach the build has, the base rim outlined over it is the reach the
/// power shipped with, and where nothing moved the two coincide into one fan.
#[component]
fn ConeDiagram(arc: f64, reach_base: f64, reach_final: f64) -> Element {
    // A 300-wide box, not 240: the 120° and 180° fans' mid-angle labels sit past the rim of a
    // narrower box and get clipped at the edge.
    let apex = (150.0, 26.0);
    let ladder_reach = 140.0;
    let widest = reach_base.max(reach_final);
    // Feet to pixels: the widest end lands exactly on the ladder rim, so the accent fan and
    // the ladder share one edge whenever reach is at or under its own widest tier.
    let per_ft = if widest > 0.0 {
        ladder_reach / widest
    } else {
        0.0
    };
    let final_px = if widest > 0.0 {
        reach_final * per_ft
    } else {
        ladder_reach
    };
    let base_px = if widest > 0.0 {
        reach_base * per_ft
    } else {
        ladder_reach
    };
    let moved = widest > 0.0 && (reach_base - reach_final).abs() > 0.5;
    rsx! {
        svg { class: "shape-diagram", view_box: "0 0 300 200", "aria-hidden": "true",
            for value in ARC_LADDER {
                {
                    let own = (arc - value).abs() < 0.5;
                    let (lx, ly) = fan_label(apex, ladder_reach, value);
                    rsx! {
                        Fan { apex, reach: ladder_reach, arc: value, own }
                        text {
                            x: "{lx}", y: "{ly}",
                            "text-anchor": "middle",
                            class: if own { "shape-label is-own" } else { "shape-label" },
                            "{value:.0}°"
                        }
                    }
                }
            }
            if !ARC_LADDER.iter().any(|value| (arc - value).abs() < 0.5) {
                // Off the ladder: the power's own fan, drawn to the same angle scale.
                {
                    let (lx, ly) = fan_label(apex, final_px, arc);
                    rsx! {
                        Fan { apex, reach: final_px, arc, own: true }
                        text {
                            x: "{lx}", y: "{ly}",
                            "text-anchor": "middle",
                            class: "shape-label is-own",
                            "{arc:.0}°"
                        }
                    }
                }
            }
            if moved {
                // The original reach, outlined over the accent fill: the composite the owner
                // asked for — the enhanced area over the original one.
                Fan { apex, reach: base_px, arc, own: false, base: true }
            }
        }
    }
}

/// One degree label at a fan's right rim edge, just past the shared rim: the ladder is read
/// like a protractor scale, and the clamp keeps the 90° fan's label (its edge points straight
/// sideways) inside the box.
fn fan_label(apex: (f64, f64), reach: f64, arc: f64) -> (String, String) {
    let rad = (arc / 2.0).to_radians();
    let x = (apex.0 + (reach + 14.0) * rad.sin()).clamp(18.0, 282.0);
    let y = (apex.1 + (reach + 14.0) * rad.cos()).clamp(10.0, 192.0);
    (format!("{x:.1}"), format!("{y:.1}"))
}

/// One fan outline (filled when it is the power's own): the apex, both edges, and the rim
/// sampled into segments so the path needs no arc flags.
#[component]
fn Fan(
    apex: (f64, f64),
    reach: f64,
    arc: f64,
    own: bool,
    /// The base rim of the composite: an accent outline, no fill, drawn over the power's own
    /// fill so the shipped reach reads inside the reach the build has.
    #[props(default = false)]
    base: bool,
) -> Element {
    let half = arc / 2.0;
    let mut path = format!("M {:.1} {:.1}", apex.0, apex.1);
    let steps = 12;
    for step in 0..=steps {
        let deg = -half + arc * (step as f64 / steps as f64);
        let rad = deg.to_radians();
        path.push_str(&format!(
            " L {:.1} {:.1}",
            apex.0 + reach * rad.sin(),
            apex.1 + reach * rad.cos()
        ));
    }
    path.push_str(" Z");
    let class = match (own, base) {
        (true, false) => "shape-fan is-own",
        (false, true) => "shape-fan is-base",
        _ => "shape-fan",
    };
    rsx! {
        path { d: "{path}", class }
    }
}

/// The sphere's range bar: the throw distance as one track with the two composited ends, the
/// DamageBar's depth grammar — base lightest in front, the build's value solid behind — on a
/// scale where the widest end fills the track, so a flat range reads as one block and a moved
/// one shows exactly how far the build reaches past (or short of) the shipped number.
#[component]
fn RangeBar(base: f64, final_: f64) -> Element {
    let x0 = 24.0;
    let track = 192.0;
    let widest = base.max(final_).max(1.0);
    let per_ft = track / widest;
    rsx! {
        g {
            rect { class: "shape-range__track", x: "{x0:.0}", y: "190", width: "{track:.0}", height: "7", rx: "3.5" }
            rect {
                class: "shape-range__fill",
                x: "{x0:.0}", y: "190", width: "{final_ * per_ft:.1}", height: "7", rx: "3.5",
            }
            rect {
                class: "shape-range__fill shape-range__fill--base",
                x: "{x0:.0}", y: "190", width: "{base * per_ft:.1}", height: "7", rx: "3.5",
            }
        }
    }
}
