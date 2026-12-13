//! The shape popup (info-panel-revamp-6): the power's own radius and arc drawn against the
//! standard ladder, the applicable one highlighted, so a reader sees where their pick stands
//! among the shapes the game actually uses.
//!
//! Hosted at the shell root like [`crate::ed_view::EdTipHost`], for the reason that module
//! gives: a grid surface clips what is inside it. The trigger is a tile in the Reach block;
//! the card carries the `power-tooltip` class so the on-screen correction
//! ([`crate::power_tooltip::KEEP_POWER_TOOLTIP_ON_SCREEN`]) flips it beside the trigger
//! instead of letting it run off the window edge.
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

/// The power's shape numbers the Reach trigger hands the popup.
#[derive(Clone, Copy, PartialEq)]
pub struct ShapeNumbers {
    pub radius: Option<f64>,
    pub arc: Option<f64>,
}

impl ShapeNumbers {
    /// `Some` exactly when the power states a radius or an arc — when a diagram has something
    /// to draw. A single-target power states neither and gets no trigger.
    pub fn of(radius: Option<f64>, arc: Option<f64>) -> Option<Self> {
        (radius.is_some() || arc.is_some()).then_some(Self { radius, arc })
    }
}

/// The open popup's target: the shape numbers plus the trigger's window coordinates, the same
/// shape [`crate::ed_view::EdHoverTarget`] carries.
#[derive(Clone)]
pub struct ShapePopupTarget {
    pub radius: Option<f64>,
    pub arc: Option<f64>,
    pub anchor_x: f64,
    pub anchor_y: f64,
}

/// This popup's own open state, offered to whatever it wraps.
#[derive(Clone, Copy)]
pub struct ShapePopup(pub Signal<Option<ShapePopupTarget>>);

/// The Reach block's trigger: a tile in the tile grammar, so the shape sits beside the numbers
/// it draws rather than in a heading far from them.
#[component]
pub fn ShapeTrigger(radius: Option<f64>, arc: Option<f64>) -> Element {
    let mut open = use_context::<ShapePopup>().0;
    rsx! {
        button {
            class: "stat-tile stat-tile--button",
            "aria-label": "Draw this power's shape against the standard ones",
            onclick: move |evt: Event<MouseData>| {
                let point = evt.client_coordinates();
                open.set(Some(ShapePopupTarget {
                    radius,
                    arc,
                    anchor_x: point.x,
                    anchor_y: point.y,
                }));
            },
            span { class: "stat-tile__value shape-glyph", "aria-hidden": "true",
                svg { view_box: "0 0 16 16", width: "16", height: "16",
                    circle { cx: "8", cy: "8", r: "6.5" }
                    path { d: "M8 8 L8 1.5 A6.5 6.5 0 0 1 12.6 3.4 Z" }
                }
            }
            span { class: "stat-tile__label", "shape" }
        }
    }
}

/// The card for the opened popup, hosted at the shell root so no panel clips it.
#[component]
pub fn ShapePopupHost() -> Element {
    let mut open = use_context::<ShapePopup>().0;
    let Some(target) = open() else {
        return rsx! {};
    };
    rsx! {
        div { class: "popover-backdrop", onclick: move |_| open.set(None) }
        div {
            class: "power-tooltip shape-popup",
            style: "left: {target.anchor_x}px; top: {target.anchor_y}px;",
            role: "dialog",
            "aria-label": "Shape",
            tabindex: "-1",
            onmounted: move |evt| async move {
                document::eval(crate::power_tooltip::KEEP_POWER_TOOLTIP_ON_SCREEN);
                let _ = evt.set_focus(true).await;
            },
            onkeydown: move |evt| {
                if evt.key() == Key::Escape {
                    open.set(None);
                }
            },
            div { class: "shape-popup__card",
                div { class: "shape-popup__head",
                    span { class: "shape-popup__title", "Shape" }
                    button {
                        class: "shape-popup__close",
                        "aria-label": "Close",
                        onclick: move |_| open.set(None),
                        "✕"
                    }
                }
                ShapeDiagram { radius: target.radius, arc: target.arc }
                div { class: "shape-popup__caption", "{caption(target.radius, target.arc)}" }
            }
        }
    }
}

/// One line stating the power's own numbers under the drawing, so the diagram always has a
/// textual anchor for what the accent marks.
fn caption(radius: Option<f64>, arc: Option<f64>) -> String {
    match (radius, arc) {
        (Some(radius), Some(arc)) => format!("{}° arc · {} ft reach", arc.round(), radius.round()),
        (Some(radius), None) => format!("{} ft radius", radius.round()),
        (None, Some(arc)) => format!("{}° arc", arc.round()),
        (None, None) => String::new(),
    }
}

/// The drawing: a circle power's radius against concentric standard rings, a cone power's arc
/// against nested standard fans. The power's own ring or fan carries the accent; a ladder mark
/// it coincides with is highlighted in place.
#[component]
fn ShapeDiagram(radius: Option<f64>, arc: Option<f64>) -> Element {
    if let Some(arc) = arc {
        return rsx! { ConeDiagram { arc } };
    }
    let radius = radius.unwrap_or(0.0);
    let scale_max = RADIUS_LADDER[RADIUS_LADDER.len() - 1].max(radius) * 1.12;
    let per_ft = 82.0 / scale_max;
    rsx! {
        svg { class: "shape-diagram", view_box: "0 0 240 190", "aria-hidden": "true",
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
        }
    }
}

/// A cone's fans: the apex at the top, the standard arcs nested at one reach, the power's own
/// arc filled. The reach itself is a number in the caption and the Reach block, not a shape
/// here — what varies between cones a reader compares is the angle.
#[component]
fn ConeDiagram(arc: f64) -> Element {
    // A 300-wide box, not 240: the 120° and 180° fans' mid-angle labels sit past the rim of a
    // narrower box and get clipped at the edge.
    let apex = (150.0, 26.0);
    let reach = 140.0;
    rsx! {
        svg { class: "shape-diagram", view_box: "0 0 300 200", "aria-hidden": "true",
            for value in ARC_LADDER {
                {
                    let own = (arc - value).abs() < 0.5;
                    let (lx, ly) = fan_label(apex, reach, value);
                    rsx! {
                        Fan { apex, reach, arc: value, own }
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
                {
                    let (lx, ly) = fan_label(apex, reach, arc);
                    rsx! {
                        Fan { apex, reach, arc, own: true }
                        text {
                            x: "{lx}", y: "{ly}",
                            "text-anchor": "middle",
                            class: "shape-label is-own",
                            "{arc:.0}°"
                        }
                    }
                }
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
fn Fan(apex: (f64, f64), reach: f64, arc: f64, own: bool) -> Element {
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
    rsx! {
        path { d: "{path}", class: if own { "shape-fan is-own" } else { "shape-fan" } }
    }
}
