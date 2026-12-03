//! The two incarnate scrubs — the Destiny's time and the Hybrid's foes — as rows any surface
//! can draw.
//!
//! Both are readings of the build, not facts in it: they live on [`CombatContext`] and never
//! travel in a saved build. Beta kept them beside the loadout they belong to; the Combat panel
//! is where the calc's other live inputs sit, so they landed there first. Discoverability is
//! the other half — a player studying their Destiny has no reason to open Combat — so the
//! Incarnate panel draws the same rows ([`IncarnateStages`]), folded and remembered on the
//! Info card's store.
//!
//! One derivation per row ([`derive_destiny_scrub`], [`derive_hybrid_cap`]): a surface asks
//! whether the row exists through the same function it draws with, so the panel's fold heading
//! and the row it heads cannot disagree about whether there is a control to offer.

use crate::build_session::BuildSession;
use crate::panels::incarnate_readout::secs;
use crate::shell::Db;
use coh_data::character::IncarnateLoadout;
use coh_data::{CombatContext, IncarnateEffects};
use dioxus::prelude::*;

/// The derived Destiny time-scrub: snap stops at each distinct tier expiry, the total
/// decay duration, and the sustained floor a scrubbed `None` (auto) resolves to.
#[derive(Clone, PartialEq)]
pub struct DestinyScrub {
    pub stops: Vec<f64>,
    pub total: f64,
    pub floor: f64,
}

/// The scrub the equipped loadout earns: `None` unless it carries an ACTIVE Destiny
/// whose timeline actually decays — a scrubber that moves no total is not drawn
/// (the convention the Hidden row and the caster-state sections keep).
pub fn derive_destiny_scrub(
    loadout: &IncarnateLoadout,
    fx: &IncarnateEffects,
) -> Option<DestinyScrub> {
    let destiny = loadout.destiny.as_ref().filter(|slot| slot.active)?;
    let id = coh_data::normalize_incarnate_power_id(&destiny.power_name);
    let timeline = fx.destiny_timeline.get(&id)?;
    let mut stops: Vec<f64> = vec![0.0];
    stops.extend(
        timeline
            .values()
            .flatten()
            .map(|tier| tier.duration)
            .filter(|&d| d > 0.0),
    );
    stops.sort_by(|a, b| a.partial_cmp(b).expect("tier durations are finite"));
    stops.dedup();
    let total = *stops.last()?;
    (total > 0.0).then(|| DestinyScrub {
        stops,
        total,
        floor: fx.destiny_sustained_floor_time(&id),
    })
}

/// Snap a raw scrub to the nearest tier expiry within two seconds, else honour the fine
/// drag. Landing on the floor stores `None` (auto), so switching powers re-defaults.
pub fn snap_destiny_time(raw: f64, stops: &[f64], floor: f64) -> Option<f64> {
    let nearest = stops
        .iter()
        .copied()
        .reduce(|best, stop| {
            if (stop - raw).abs() < (best - raw).abs() {
                stop
            } else {
                best
            }
        })
        .unwrap_or(raw);
    let next = if (nearest - raw).abs() <= 2.0 {
        nearest
    } else {
        raw
    };
    (next != floor).then_some(next)
}

/// The per-foe ceiling of the equipped Hybrid's stacking layer: `None` when nothing
/// stacks per enemy — or the slot is toggled off, which is when the layer contributes
/// nothing — so the foe slider is absent rather than inert.
pub fn derive_hybrid_cap(loadout: &IncarnateLoadout, fx: &IncarnateEffects) -> Option<u32> {
    let hybrid = loadout.hybrid.as_ref().filter(|slot| slot.active)?;
    let effects = fx
        .hybrid_effects
        .get(&coh_data::normalize_incarnate_power_id(&hybrid.power_name))?;
    (effects.max_targets > 0.0 && !effects.per_target.is_empty())
        .then_some(effects.max_targets as u32)
}

/// The Destiny time scrubber: snap stops at each distinct tier expiry, auto (unset) reads the
/// sustained floor, and every stop feeds `destiny_time` so the whole dashboard re-resolves
/// live with it. Landing on the floor stores unset again, so a power swap re-defaults.
/// Renders nothing on a build whose equipped Destiny does not decay.
#[component]
pub fn DestinyTimeRow(database: Option<Db>) -> Element {
    let session = use_context::<BuildSession>();
    let scrub = {
        let build = session.build.read();
        database.as_ref().and_then(|database| {
            derive_destiny_scrub(&build.incarnates, &database.0.incarnate_effects)
        })
    };
    let Some(scrub) = scrub else {
        return rsx! {};
    };
    let CombatContext { destiny_time, .. } = session.build.read().combat.clone();

    let is_auto = destiny_time.is_none();
    let shown = destiny_time.unwrap_or(scrub.floor).min(scrub.total);
    let expired = shown >= scrub.total;
    let stops = scrub.stops.clone();
    let floor = scrub.floor;

    rsx! {
        div { class: "combat-row combat-row-stack",
            span { class: "combat-label",
                "Destiny @ {secs(shown)}"
                if is_auto && !expired {
                    span { class: "combat-hint", "floor" }
                }
                if expired {
                    span { class: "combat-hint", "expired" }
                }
            }
            div { class: "slider combat-slider",
                input {
                    r#type: "range",
                    min: "0",
                    max: "{scrub.total}",
                    step: "0.5",
                    value: "{shown}",
                    "aria-label": "Seconds after the Destiny cast",
                    onchange: move |evt: Event<FormData>| {
                        let Ok(raw) = evt.value().parse::<f64>() else {
                            return;
                        };
                        let next = snap_destiny_time(raw, &stops, floor);
                        session.commit(move |s| s.combat.destiny_time = next);
                    },
                }
            }
            div { class: "combat-stops",
                for stop in scrub.stops.iter().copied() {
                    {
                        let is_floor = stop == floor;
                        let label = if stop == 0.0 {
                            "Peak".to_string()
                        } else if is_floor {
                            "Floor".to_string()
                        } else {
                            secs(stop)
                        };
                        let active = if is_floor {
                            is_auto || shown == stop
                        } else {
                            !is_auto && shown == stop
                        };
                        rsx! {
                            button {
                                key: "{stop}",
                                class: "combat-stop",
                                r#type: "button",
                                class: if active { "is-active" } else { "" },
                                onclick: move |_| {
                                    session.commit(move |s| {
                                        s.combat.destiny_time =
                                            (!is_floor).then_some(stop);
                                    });
                                },
                                {label}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The Hybrid's foe count: its per-enemy layer stacks once per foe inside its sphere, up to
/// the equipped tier's own cap. The readout and the commit both clamp to that cap, so
/// dropping to a smaller tier cannot leave a stale nine-foe reading standing on a power that
/// caps at four. Renders nothing on a build whose equipped Hybrid has no per-foe layer.
#[component]
pub fn HybridFoesRow(database: Option<Db>) -> Element {
    let session = use_context::<BuildSession>();
    let cap = {
        let build = session.build.read();
        database.as_ref().and_then(|database| {
            derive_hybrid_cap(&build.incarnates, &database.0.incarnate_effects)
        })
    };
    let Some(cap) = cap else {
        return rsx! {};
    };
    let CombatContext {
        hybrid_targets_hit, ..
    } = session.build.read().combat.clone();
    let shown = hybrid_targets_hit.unwrap_or(0).min(cap);

    rsx! {
        div { class: "combat-row combat-row-stack",
            span { class: "combat-label",
                "Foes in range: {shown}"
                if shown == 0 {
                    span { class: "combat-hint", "solo" }
                }
            }
            div { class: "slider combat-slider",
                input {
                    r#type: "range",
                    min: "0",
                    max: "{cap}",
                    step: "1",
                    value: "{shown}",
                    "aria-label": "Enemies inside the Hybrid's radius",
                    onchange: move |evt: Event<FormData>| {
                        let Ok(foes) = evt.value().parse::<u32>() else {
                            return;
                        };
                        session.commit(move |s| {
                            s.combat.hybrid_targets_hit =
                                (foes > 0).then_some(foes.min(cap));
                        });
                    },
                }
            }
            div { class: "combat-stops",
                for foes in 0..=cap {
                    {
                        let active = foes == shown;
                        rsx! {
                            button {
                                key: "{foes}",
                                class: "combat-stop",
                                r#type: "button",
                                class: if active { "is-active" } else { "" },
                                onclick: move |_| {
                                    session.commit(move |s| {
                                        s.combat.hybrid_targets_hit =
                                            (foes > 0).then_some(foes);
                                    });
                                },
                                "{foes}"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The stage scrubs as the Incarnate panel draws them: one foldable block per row the
/// equipped loadout earns, so the controls sit beside the sockets they belong to instead of
/// only in Combat. A build with neither row draws nothing — the panel keeps its whole height
/// for the sockets.
#[component]
pub fn IncarnateStages(database: Db) -> Element {
    let session = use_context::<BuildSession>();
    let (has_destiny, has_hybrid) = {
        let build = session.build.read();
        let fx = &database.0.incarnate_effects;
        (
            derive_destiny_scrub(&build.incarnates, fx).is_some(),
            derive_hybrid_cap(&build.incarnates, fx).is_some(),
        )
    };
    if !has_destiny && !has_hybrid {
        return rsx! {};
    }
    // Each block's fold is the Info card's persisted preference, the same store the inherent
    // panels ride: folding a row is a statement about the reader, not about the build.
    let folds = try_use_context::<crate::info_fold_store::InfoFolds>().map(|f| f.0);
    let fold =
        |id: &str| folds.map(|folds| crate::info_fold_store::InfoFold::new(folds, id.to_string()));

    rsx! {
        div { class: "incarnate-stages",
            if has_destiny {
                crate::panels::info::FoldedBlock {
                    title: "Destiny time".to_string(),
                    fold: fold(crate::info_fold_store::section::INCARNATE_DESTINY_TIME),
                    DestinyTimeRow { database: Some(database.clone()) }
                }
            }
            if has_hybrid {
                crate::panels::info::FoldedBlock {
                    title: "Foes in range".to_string(),
                    fold: fold(crate::info_fold_store::section::INCARNATE_HYBRID_FOES),
                    HybridFoesRow { database: Some(database.clone()) }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coh_data::character::{IncarnateLoadout, IncarnateSlot};
    use coh_data::{DestinyTimelineTier, HybridEffects};
    use std::collections::HashMap;

    fn slot(entry: Option<(&str, bool)>) -> Option<IncarnateSlot> {
        entry.map(|(power_name, active)| IncarnateSlot {
            power_name: power_name.into(),
            active,
        })
    }

    fn loadout_with(
        destiny: Option<(&str, bool)>,
        hybrid: Option<(&str, bool)>,
    ) -> IncarnateLoadout {
        IncarnateLoadout {
            destiny: slot(destiny),
            hybrid: slot(hybrid),
            ..Default::default()
        }
    }

    fn fx_with(
        timelines: Vec<(&str, Vec<f64>)>,
        hybrid: Option<(&str, HybridEffects)>,
    ) -> IncarnateEffects {
        let destiny_timeline = timelines
            .into_iter()
            .map(|(id, durations)| {
                let tiers = durations
                    .into_iter()
                    .map(|duration| DestinyTimelineTier {
                        value: 1.0,
                        duration,
                    })
                    .collect::<Vec<_>>();
                (
                    id.to_string(),
                    HashMap::from([("endurance".to_string(), tiers)]),
                )
            })
            .collect();
        let hybrid_effects = hybrid
            .into_iter()
            .map(|(id, fx)| (id.to_string(), fx))
            .collect();
        IncarnateEffects {
            destiny_timeline,
            hybrid_effects,
            ..Default::default()
        }
    }

    #[test]
    fn destiny_scrub_needs_an_active_decaying_power() {
        let fx = fx_with(vec![("ageless", vec![3.0, 12.0, 45.0])], None);
        let scrub = derive_destiny_scrub(
            &loadout_with(Some(("Incarnate.Destiny.Ageless", true)), None),
            &fx,
        )
        .unwrap();
        assert_eq!(scrub.stops, vec![0.0, 3.0, 12.0, 45.0]);
        assert_eq!(scrub.total, 45.0);
        assert_eq!(scrub.floor, 12.0);
        let inactive = derive_destiny_scrub(
            &loadout_with(Some(("Incarnate.Destiny.Ageless", false)), None),
            &fx,
        );
        assert!(inactive.is_none());
        assert!(derive_destiny_scrub(&loadout_with(None, None), &fx).is_none());
    }

    #[test]
    fn scrub_snaps_to_a_near_stop_and_the_floor_reads_auto() {
        let stops = [0.0, 3.0, 12.0, 45.0];
        assert_eq!(snap_destiny_time(13.2, &stops, 12.0), None);
        assert_eq!(snap_destiny_time(1.5, &stops, 12.0), Some(0.0));
        assert_eq!(snap_destiny_time(15.0, &stops, 12.0), Some(15.0));
        assert_eq!(snap_destiny_time(43.5, &stops, 12.0), Some(45.0));
    }

    #[test]
    fn hybrid_cap_follows_the_equipped_power_and_its_toggle() {
        let per_foe = HybridEffects {
            tree: "melee_core".into(),
            per_target: HashMap::from([("regeneration".to_string(), 0.01)]),
            max_targets: 7.0,
            ..Default::default()
        };
        let fx = fx_with(vec![], Some(("invincibility", per_foe.clone())));
        let equipped = loadout_with(None, Some(("Incarnate.Hybrid.Invincibility", true)));
        assert_eq!(derive_hybrid_cap(&equipped, &fx), Some(7));
        let toggled_off = loadout_with(None, Some(("Incarnate.Hybrid.Invincibility", false)));
        assert_eq!(derive_hybrid_cap(&toggled_off, &fx), None);
        let no_layer = fx_with(
            vec![],
            Some((
                "invincibility",
                HybridEffects {
                    max_targets: 0.0,
                    ..per_foe
                },
            )),
        );
        assert_eq!(derive_hybrid_cap(&equipped, &no_layer), None);
    }
}
