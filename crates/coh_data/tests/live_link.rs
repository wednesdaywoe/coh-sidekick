//! A live link carries the build itself in the URL fragment. What goes in comes back out,
//! minus the owner's shopping progress, and the encoder never writes a link the reader refuses.
//! The VEAT round trip is in `veat_branch_picks_keep_their_set.rs`, beside its fixture.

use coh_data::import_link::{
    decode_fragment, encode_build, encode_fragment, EncodeError, LinkPayload,
};
use coh_data::{
    granted_inherents, skif, sync_granted_powers, CharacterState, DatasetId, InherentCategory,
    InherentGrant, PowerDatabase,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn database(dataset: DatasetId) -> PowerDatabase {
    let path = root()
        .join("contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads")
}

fn json(fragment: &str) -> String {
    match decode_fragment(fragment).expect("the fragment decodes") {
        LinkPayload::Json(text) => text,
        other => panic!("expected JSON, got {other:?}"),
    }
}

/// The beta's own share links, so these builds were written by someone else's encoder.
fn beta_fragments() -> Vec<(PathBuf, String)> {
    let dir = root().join("fixtures/import-link/planner");
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir:?}: {e}"))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "frag"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("fragment reads");
            (path, text)
        })
        .collect();
    out.sort();
    assert!(out.len() >= 8, "the corpus is all there: {}", out.len());
    out
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn old_beta_links_still_decode() {
    for (path, fragment) in beta_fragments() {
        assert_eq!(
            skif::probe_version(&json(&fragment)),
            Some(4),
            "{}",
            name(&path)
        );
    }
}

/// Open each beta link, copy it as a live link, open that: the same build, across all three
/// forks the corpus covers.
#[test]
fn a_build_comes_back_from_its_own_link() {
    let mut databases: BTreeMap<&str, PowerDatabase> = BTreeMap::new();
    for (path, fragment) in beta_fragments() {
        let text = json(&fragment);
        let dataset = skif::probe_dataset(&text).expect("the link names its fork");
        let db = databases
            .entry(dataset.as_str())
            .or_insert_with(|| database(dataset));
        let mut opened = settle(
            skif::legacy::decode_legacy(&text, db)
                .unwrap_or_else(|e| panic!("{}: {e}", name(&path)))
                .build,
            db,
        );

        let link = encode_build(&opened, db).expect("encodes");
        let back = settle(
            skif::decode(&json(&link), db)
                .unwrap_or_else(|e| panic!("{}: {e}", name(&path)))
                .build,
            db,
        );

        // Progress stays home by design; the strip test grades that. Slot-order entries for
        // powers the build lacks are dropped by every save (unfiled-121); some beta files carry
        // a whole earlier build's worth.
        clear_progress(&mut opened);
        opened.slot_order = coh_data::slot_levels::live_slot_order(&opened)
            .cloned()
            .collect();
        assert!(
            back == opened,
            "{}: {}",
            name(&path),
            differences(&opened, &back)
        );
    }
}

/// The grant syncs the app runs after any read (`build_io::adopt_as`). A file lists only the
/// inherents the player changed; these put the rest back.
fn settle(mut state: CharacterState, db: &PowerDatabase) -> CharacterState {
    let grants = db.inherent_grants().unwrap().expect("an inherent list");
    let auto = db
        .leveling_schedule
        .as_ref()
        .map(|schedule| schedule.auto_granted_slot_levels.clone())
        .unwrap_or_default();
    let archetype = archetype_inherent(&state, db);
    state.inherents = granted_inherents(
        &grants,
        archetype.as_ref(),
        &auto,
        state.level,
        &state.inherents,
    );
    sync_granted_powers(&mut state, db);
    state
}

/// The app's `inherents::archetype_inherent`, which lives in the app crate.
fn archetype_inherent(state: &CharacterState, db: &PowerDatabase) -> Option<InherentGrant> {
    let declared = db
        .archetypes()
        .ok()?
        .get(state.archetype.id.as_deref()?)?
        .inherent
        .name
        .clone();
    let power = db.archetype_inherent(&declared)?;
    Some(InherentGrant {
        internal_name: power.ident().to_string(),
        name: power.name.clone(),
        category: InherentCategory::Archetype,
        max_slots: power.max_slots().unwrap_or(0),
        full_name: None,
        granted_at_level: None,
    })
}

/// The top-level fields that differ, so a failure names them instead of printing two builds.
fn differences(before: &CharacterState, after: &CharacterState) -> String {
    let (serde_json::Value::Object(a), serde_json::Value::Object(b)) = (
        serde_json::to_value(before).unwrap(),
        serde_json::to_value(after).unwrap(),
    ) else {
        unreachable!("a build serialises to an object")
    };
    a.iter()
        .filter(|(key, value)| b.get(*key) != Some(value))
        .map(|(key, value)| {
            format!(
                "\n  {key}: {value} -> {}",
                b.get(key).unwrap_or(&serde_json::Value::Null)
            )
        })
        .collect()
}

fn clear_progress(build: &mut CharacterState) {
    build.enhancement_acquired.clear();
    build.shopping_acquired.clear();
    build.crafting_obtained.clear();
    build.crafting_salvage_checked.clear();
}

/// The beta spelled one Arachnos power `Ws_…` where the dataset spells it `WS_…`. The pick
/// resolves either way; its slot levels have to follow it.
#[test]
fn a_respelled_power_keeps_its_slot_levels() {
    let db = database(DatasetId::Homecoming);
    let fragment = std::fs::read_to_string(
        root().join("fixtures/import-link/planner/homcoming-level-up-arachnos.frag"),
    )
    .expect("fragment reads");
    let build = skif::legacy::decode_legacy(&json(&fragment), &db)
        .expect("decodes")
        .build;
    let live = coh_data::slot_levels::live_slot_order(&build).count();
    assert_eq!(live, build.slot_order.len(), "every entry addresses a slot");
    assert!(build
        .slot_order
        .iter()
        .any(|entry| entry.power_name == "WS_Wide_Area_Web_Grenade"));
}

#[test]
fn the_owners_progress_stays_home() {
    let db = database(DatasetId::Homecoming);
    let mut build = CharacterState::empty(DatasetId::Homecoming);
    build
        .enhancement_acquired
        .insert("generic:Defense|50|0|0".into(), 3);
    build
        .shopping_acquired
        .insert("S_DetailedReports".into(), 2);
    build.crafting_obtained.insert("alpha:node".into());
    build
        .crafting_salvage_checked
        .insert("alpha:node:S_DetailedReports".into());

    let text = json(&encode_build(&build, &db).expect("encodes"));
    let back = skif::decode(&text, &db).expect("reads").build;
    assert!(
        back.enhancement_acquired.is_empty(),
        "enhancement_acquired rode along"
    );
    assert!(
        back.shopping_acquired.is_empty(),
        "shopping_acquired rode along"
    );
    assert!(
        back.crafting_obtained.is_empty(),
        "crafting_obtained rode along"
    );
    assert!(
        back.crafting_salvage_checked.is_empty(),
        "crafting_salvage_checked rode along"
    );
}

#[test]
fn any_text_comes_back_unchanged() {
    for text in [
        "{}",
        "a",
        "ab",
        "abc",
        "{\"version\":5}",
        "héllo ✓ — \u{1F600}",
    ] {
        let fragment = encode_fragment(text).expect("encodes");
        assert!(
            fragment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "URL-safe: {fragment}"
        );
        let back = match decode_fragment(&fragment) {
            Ok(LinkPayload::Json(t)) => t,
            // Not JSON and not a /buildsave, so the reader refuses it: check the bytes instead.
            Err(_) if !text.starts_with('{') => continue,
            other => panic!("{text:?}: {other:?}"),
        };
        assert_eq!(back, text);
    }
}

/// Small deterministic noise, so deflate can't shrink it much.
fn noise(len: usize) -> String {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let body: String = (1..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from(b'!' + (state % 94) as u8)
        })
        .collect();
    format!("{{{body}")
}

#[test]
fn a_build_too_large_for_the_reader_is_refused() {
    // Over the inflated bound, however well it compresses.
    let long = format!("{{{}", " ".repeat(1 << 20));
    assert!(matches!(
        encode_fragment(&long),
        Err(EncodeError::TooLarge { limit, .. }) if limit == 1 << 20
    ));
    // Under the inflated bound, but too noisy to fit the fragment bound once encoded.
    assert!(matches!(
        encode_fragment(&noise(1 << 20)),
        Err(EncodeError::TooLarge { size, .. }) if size > 1 << 20
    ));
}

/// Whatever the encoder hands out, the reader opens.
#[test]
fn every_link_it_writes_opens() {
    for len in [1usize << 10, 1 << 19, 3 << 18, (1 << 20) - 1, 1 << 20] {
        let text = noise(len);
        if let Ok(fragment) = encode_fragment(&text) {
            assert_eq!(json(&fragment), text, "len {len}");
        }
    }
}
