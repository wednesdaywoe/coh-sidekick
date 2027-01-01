//! Reading a click buff at an elapsed time — the tiered decay model.
//!
//! A power like Dark Armor's Obscure Sustenance states its decay as several same-effect atoms
//! with growing durations (`+172% regeneration for 10s`, the same again for 20s, and `+100% for
//! 60s`). With no time chosen every atom contributes, which is the peak right after the cast.
//! Choosing a time since cast keeps only the atoms whose own duration still runs, so the totals
//! and the power card step down through those bands honestly instead of reading one flat 60s
//! buff. The model is deliberately atom-level: any click buff whose timed atoms have more than
//! one duration can be scrubbed, with no name table.

use coh_data::{AtomicEffect, EffectType, Power};
use std::borrow::Cow;

/// How many distinct positive durations a scrubbable click buff carries, and whether the power
/// is one. A click power that deals damage is excluded: time-scrubbing an attack's DoTs is a
/// different question from a decaying buff, and `PowerView` already owns the damage timelines.
fn is_click_buff(power: &Power) -> bool {
    let click = power
        .extra
        .get("powerType")
        .and_then(|v| v.as_str())
        .is_some_and(|t| t.eq_ignore_ascii_case("click"));
    if !click {
        return false;
    }
    !power
        .atoms
        .iter()
        .any(|a| a.effect_type == Some(EffectType::Damage))
}

/// An atom whose duration belongs to the buff timeline rather than being a one-shot instant
/// effect. Damage/mez/meta rows are outside the buff decay model; the outer `is_click_buff`
/// already excludes damaging powers, and this keeps a mez rider from inventing a bogus stop.
fn timed_buff_atom(atom: &AtomicEffect) -> bool {
    !matches!(
        atom.effect_type,
        Some(EffectType::Damage | EffectType::Mez | EffectType::Meta | EffectType::ExecutePower)
    )
}

/// The scrub stops of a tiered click buff, in seconds: the peak (`0`) followed by each distinct
/// duration its timed buff atoms carry. `None` when the power is not a click buff or has only
/// one duration (a plain click buff has nothing to scrub).
pub fn tiered_buff_stops(power: &Power) -> Option<Vec<f64>> {
    if !is_click_buff(power) {
        return None;
    }
    let mut durations: Vec<f64> = power
        .atoms
        .iter()
        .filter(|a| timed_buff_atom(a))
        .filter_map(|a| a.duration.filter(|d| *d > 0.0))
        .collect();
    durations.sort_by(|a, b| a.total_cmp(b));
    durations.dedup();
    if durations.len() < 2 {
        return None;
    }
    let mut stops = vec![0.0];
    stops.extend(durations);
    stops.sort_by(|a, b| a.total_cmp(b));
    stops.dedup();
    Some(stops)
}

/// The power as it stands `elapsed` seconds after its cast: every atom whose positive duration
/// has already run is dropped, while instantaneous atoms (duration absent or zero) stay.
///
/// `None` or a non-positive elapsed time borrows the power untouched, so a build at the default
/// peak is byte-for-byte the prior behaviour. The caller is expected to look the elapsed value
/// up only for a power [`tiered_buff_stops`] offered.
pub fn power_at_elapsed<'a>(power: &'a Power, elapsed: Option<f64>) -> Cow<'a, Power> {
    let Some(elapsed) = elapsed.filter(|t| *t > 0.0) else {
        return Cow::Borrowed(power);
    };
    let keep = |a: &AtomicEffect| match a.duration {
        Some(duration) if duration > 0.0 => duration > elapsed,
        _ => true,
    };
    if power.atoms.iter().all(keep) {
        return Cow::Borrowed(power);
    }
    let mut out = power.clone();
    out.atoms.retain(keep);
    Cow::Owned(out)
}

/// Snap a dragged time to the nearest stop when it lands within a second of one; otherwise keep
/// the fine value. `0` is the peak and clears the stored scrub in the caller.
pub fn snap_buff_time(raw: f64, stops: &[f64]) -> f64 {
    let Some(nearest) = stops
        .iter()
        .copied()
        .min_by(|a, b| (*a - raw).abs().total_cmp(&(*b - raw).abs()))
    else {
        return raw;
    };
    if (nearest - raw).abs() <= 1.0 {
        nearest
    } else {
        raw
    }
}
