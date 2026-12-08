//! RB4e's surface: saving a build to the shared repository, and the one-click short link.
//!
//! Two acts, and they differ in more than how many clicks they take.
//!
//! * **Save** opens a surface, because a shared build is a post: it has a name, a description,
//!   tags and — decisively — a visibility, and none of those have a right answer the app could
//!   pick. It creates a row and keeps the owner token the server mints.
//! * **Copy short link** opens nothing. It is the act the forum export cannot offer: a URL, on
//!   the clipboard, in one click. It creates an `unlisted` row the first time and UPDATES that
//!   same row every time after, which is what the fingerprint cache in [`super::owner_store`] is
//!   for — an unchanged build re-copies with no network call at all.
//!
//! # What the build travels as
//!
//! [`coh_data::skif::encode`], which writes **v5**. That is this app's own format and the only
//! one it can write losslessly: v4 has no field for `origin`, `stances` or `powerState`, spells
//! modes as an array that cannot express an explicitly-off one, and packs booster and relative
//! level onto a single ambiguous `boost`. Writing v4 to stay readable by the beta would quietly
//! diminish the user's own build on a round trip, which is a worse bargain than it looks.
//!
//! The live beta reads v1–v4 and, until 2026-09-16, treated *everything else* as v1 — so a v5 row
//! rendered there as a mangled build rather than an error. That was closed at the other end
//! rather than worked around here: `buildStore.ts`'s import now refuses a version it does not
//! know, by name, instead of guessing. A v5 row opened in the beta during the overlap is a stated
//! refusal, and the fix arrives when RB4i cuts the origin over.
//!
//! # Where the preview comes from
//!
//! The same [`crate::preview_card::render_preview_png`] RB4d built, so a card posted at share
//! time and a card backfilled later are the same card. Best-effort in the beta's sense — a
//! capture failure omits the field and the server keeps whatever image the row had — but never
//! mute: `share-build` shape-checks nothing about the image beyond its size, so a refusal here
//! would be the upload failing, and that is worth the console line.

use super::account::Account;
use super::owner_store::{self, QuickShare};
use super::shared_builds::{
    self, BuildVisibility, RateLimitAction, ShareError, ShareInput, Shared, SharedBuildSummary,
    CURRENT_PREVIEW_TEMPLATE_VERSION,
};
use super::tag_vocab;
use crate::build_session::BuildSession;
use crate::modal::{Modal, ModalSize};
use crate::panels::stats::BuildTotals;
use crate::shell::Db;
use coh_data::character::CharacterState;
use dioxus::prelude::*;

/// Raised by the main menu's save row; owned by the shell.
#[derive(Clone, Copy)]
pub struct SaveBuildOpen(pub Signal<bool>);

// ============================================================
// The pure half.
// ============================================================

/// The identity columns `share-build` files a row under.
///
/// These are the SEARCH columns — what the browser's archetype and powerset filters match on,
/// and what a card draws before anyone opens it. They are resolved from the loaded database
/// rather than read back out of the encoded build, because a build file carries ids and the
/// display name of an id is whatever the dataset calls it today.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildIdentity {
    pub archetype: String,
    pub archetype_name: String,
    pub primary_set: String,
    pub primary_name: String,
    pub secondary_set: String,
    pub secondary_name: String,
    pub level: u8,
}

/// Read a build's identity columns against the loaded database.
///
/// Every field falls back to the empty string rather than to a placeholder, because the server
/// validates three of them (`archetype`, `primary_set`, `secondary_set` must be non-empty) and an
/// invented value would turn "this build has no archetype yet" into a row filed under a
/// fabricated one. An empty string is refused loudly at the function; "Unknown" would not be.
pub fn identity_of(build: &CharacterState, database: &Db) -> BuildIdentity {
    BuildIdentity {
        archetype: build.archetype.id.clone().unwrap_or_default(),
        archetype_name: crate::naming::archetype_name(build, database).unwrap_or_default(),
        primary_set: build.primary.id.clone().unwrap_or_default(),
        primary_name: crate::naming::powerset_name(&build.primary, database).unwrap_or_default(),
        secondary_set: build.secondary.id.clone().unwrap_or_default(),
        secondary_name: crate::naming::powerset_name(&build.secondary, database)
            .unwrap_or_default(),
        level: build.level,
    }
}

/// Whether a build carries what the function requires before any call is worth making.
///
/// `share-build/index.ts:139` refuses a build with no archetype, primary or secondary with a 400.
/// Checking here is not enforcement of a server rule — it is refusing to spend a rate-limit slot
/// on a request whose answer is already known, and being able to say which field is missing
/// rather than relaying "Build must have an archetype, primary, and secondary powerset".
pub fn missing_identity(identity: &BuildIdentity) -> Option<&'static str> {
    if identity.archetype.is_empty() {
        return Some("an archetype");
    }
    if identity.primary_set.is_empty() {
        return Some("a primary powerset");
    }
    if identity.secondary_set.is_empty() {
        return Some("a secondary powerset");
    }
    None
}

/// Split the tag field into the list the server stores.
///
/// Comma-separated, trimmed, empties dropped, deduplicated, and cut to ten — the server slices to
/// ten itself (`share-build/index.ts:235`), so cutting here only means the user sees what will
/// actually be kept rather than watching three tags vanish server-side.
///
/// A typed tag that IS a curated one is folded onto the curated spelling ([`tag_vocab::canonical`]),
/// so `perma hasten` filters alongside the chip. Anything else is kept exactly as typed — the
/// free-text field is there precisely for the tags nobody anticipated.
pub fn parse_tags(raw: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in raw.split(',') {
        let tag = tag.trim();
        if tag.is_empty() || tags.iter().any(|kept| kept.eq_ignore_ascii_case(tag)) {
            continue;
        }
        tags.push(match tag_vocab::canonical(tag) {
            Some(curated) => curated.to_string(),
            None => tag.to_string(),
        });
        if tags.len() == tag_vocab::MAX_TAGS {
            break;
        }
    }
    tags
}

/// The tag list a save actually sends: the chips the author ticked, then whatever they typed
/// beside them.
///
/// Chips first because they are the ones the browser can filter on, and the cut at
/// [`tag_vocab::MAX_TAGS`] has to fall somewhere. Deduplicated across BOTH halves, since typing
/// `budget` into the free-text box while `Budget` is ticked is the obvious way to end up paying
/// twice for one tag.
pub fn combine_tags(chosen: &[String], raw: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in chosen
        .iter()
        .map(String::as_str)
        .chain(parse_tags(raw).iter().map(String::as_str))
    {
        if tag.is_empty() || tags.iter().any(|kept| kept.eq_ignore_ascii_case(tag)) {
            continue;
        }
        tags.push(tag.to_string());
        if tags.len() == tag_vocab::MAX_TAGS {
            break;
        }
    }
    tags
}

/// A saved row's tags split back into the dialog's two halves: the curated ones as chips, in
/// the vocabulary's spelling, and the rest as the free-text line they were typed into.
pub fn split_tags(saved: &[String]) -> (Vec<String>, String) {
    let mut chips = Vec::new();
    let mut typed = Vec::new();
    for tag in saved {
        match tag_vocab::canonical(tag) {
            Some(curated) => chips.push(curated.to_string()),
            None => typed.push(tag.as_str()),
        }
    }
    (chips, typed.join(", "))
}

/// The visibility a save sends. A new row states one. An update sends one only when the user
/// changed it here, so re-saving can't revert a visibility set elsewhere since, and a holder of
/// only an owner token (who may not publish) can update the build without asking to.
pub fn sent_visibility(
    chosen: BuildVisibility,
    target: Option<&SharedBuildSummary>,
) -> Option<BuildVisibility> {
    match target {
        Some(row) if row.visibility == chosen => None,
        _ => Some(chosen),
    }
}

/// Encode the working build the way it travels, and hand back the parsed envelope. The owner's
/// shopping progress goes only on a row only they can read ([`keeps_progress`]); the server
/// strips it from any row that is or becomes readable by others, so a stale guess here is safe.
///
/// Parsed rather than passed as text because `build_json` is a JSON *value* in the payload, not a
/// string containing JSON — a stringified build would store as a quoted blob and every reader of
/// the column, this app's included, would fail to find `version` in it.
pub fn build_envelope(
    build: &CharacterState,
    database: &Db,
    keep_progress: bool,
) -> Result<serde_json::Value, String> {
    let text = match keep_progress {
        true => coh_data::skif::encode(build, database),
        false => coh_data::skif::encode_shared(build, database),
    }
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Whether a save chosen at this visibility carries the owner's shopping progress: only a
/// private row, which nobody else can open.
pub fn keeps_progress(chosen: BuildVisibility) -> bool {
    chosen == BuildVisibility::Private
}

/// Assemble the save, given everything already resolved.
///
/// Split from the click handler so the shape of a save is gradeable without a runtime: which
/// fields carry through from the form, and which `None` means "let the server decide".
#[allow(clippy::too_many_arguments)]
pub fn share_input(
    identity: &BuildIdentity,
    build_json: serde_json::Value,
    name: &str,
    description: &str,
    author_name: &str,
    server: &str,
    tags: Vec<String>,
    visibility: Option<BuildVisibility>,
    existing_id: Option<String>,
    preview_image_base64: Option<String>,
) -> ShareInput {
    ShareInput {
        name: name.trim().to_string(),
        description: description.trim().to_string(),
        archetype: identity.archetype.clone(),
        archetype_name: identity.archetype_name.clone(),
        primary_set: identity.primary_set.clone(),
        primary_name: identity.primary_name.clone(),
        secondary_set: identity.secondary_set.clone(),
        secondary_name: identity.secondary_name.clone(),
        level: identity.level,
        author_name: author_name.to_string(),
        server: server.to_string(),
        tags,
        build_json,
        visibility,
        existing_id,
        preview_image_base64,
        portrait: shared_builds::PortraitChange::Keep,
    }
}

/// The metadata edit the beta calls `updateBuildMetadata` — a re-save of an existing row with new
/// name/description/tags and the SAME build.
///
/// It is `shareBuild` with an `existingId` and no `visibility`, which is why it has no edge
/// function of its own and why a grep for one would not find it. The omitted visibility is the
/// whole point: editing a description must not republish a build the user made private.
///
/// **No surface calls this yet, and the allow below is that fact written down.** RB4e ported the
/// call; the form that would send it is the beta's `?edit=true` deep link, which no row has
/// claimed. Scoped to this item on purpose: RB4g deleted the module-wide allow this used to hide
/// under, and found two unrelated items under it that nobody had meant to keep.
///
/// **Kept in the 2026-09-26 sweep that deleted five other uncalled items, and the reason for the
/// difference is that this one is a feature waiting for a screen rather than a leftover.** What it
/// does -- re-save an existing row with a new name, description and tags, and NO visibility -- is
/// wanted; nothing else in this repo does it. The line that stood here claimed "the test beneath
/// it" is what would go red if the omitted visibility were ever sent. There is no test beneath it,
/// here: that sentence came from `coh-sidekick-1.0`, where one test calls this function and
/// nothing else does. So the omitted `None` below is currently unguarded, and editing a
/// description must still never republish a build the user made private -- read the argument
/// above before touching it.
#[allow(dead_code)]
pub fn metadata_patch(
    existing: &shared_builds::SharedBuild,
    identity: &BuildIdentity,
    name: &str,
    description: &str,
    tags: Vec<String>,
) -> ShareInput {
    share_input(
        identity,
        existing.build_json.clone(),
        name,
        description,
        &existing.summary.author_name,
        &existing.summary.server,
        tags,
        // Never sent — see the doc above.
        None,
        Some(existing.summary.id.clone()),
        None,
    )
}

// ============================================================
// The two acts.
// ============================================================

/// Whether the viewer may edit this build — the beta's `isOwnedBuild`.
///
/// Two independent claims, and either is enough, because they are the two the SERVER accepts:
/// an owner token this browser holds for that exact row, or a session whose account id is the
/// row's `user_id`. A token-owned build stays editable after sign-out, which is the point of the
/// token; an account-owned one stays editable from any browser, which is the point of claiming.
///
/// `user_id.is_some()` is checked rather than implied. Without it, a signed-out viewer looking at
/// an anonymous build compares `None == None` and every visitor owns every anonymous row.
pub fn is_owned(
    build: &shared_builds::SharedBuildSummary,
    owner_token: Option<&str>,
    user_id: Option<&str>,
) -> bool {
    if owner_token.is_some() {
        return true;
    }
    user_id.is_some() && build.user_id.as_deref() == user_id
}

/// What a save produced, for the surface to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    pub id: String,
    pub updated: bool,
    /// The bucket the server metered this save against, and what is left in it.
    pub remaining: Option<(RateLimitAction, u32)>,
}

/// Render the build's social card, or `None` if it could not be drawn.
///
/// Best-effort by contract: the field is then simply absent from the payload, and `share-build`
/// leaves whatever image the row already had rather than nulling it (`share-build/index.ts:295`).
async fn capture_preview(
    build: &CharacterState,
    database: &Db,
    totals: &coh_math::CalculatedTotals,
) -> Option<String> {
    let art = crate::power_art::load_for(build, database).await;
    match crate::preview_card::render_preview_png(build, database, totals, &art) {
        Ok(bytes) => Some(crate::clipboard::base64(&bytes)),
        Err(reason) => {
            // Not mute: the card is what every unfurl of this link will show, and a save that
            // silently shipped without one is the state RB4d's backfill exists to repair.
            let msg = format!("preview capture failed, sharing without one: {reason}");
            // JSON string literal rather than `{:?}` — F29, and the same rule as the sibling
            // site in `browser.rs`.
            if let Ok(literal) = serde_json::to_string(&msg) {
                let _ = document::eval(&format!("console.error({literal});"));
            }
            None
        }
    }
}

/// Keep the owner token a create minted. The only copy that will ever exist — the row stores a
/// SHA-256 of it, and the server never sends it twice.
async fn keep_owner_token(shared: &Shared) {
    if let Some(token) = &shared.owner_token {
        owner_store::remember_owner_token(&shared.id, token).await;
    }
}

/// Save the working build, creating a row or updating one.
pub async fn save(
    account: &Account,
    input: ShareInput,
    signed_in: bool,
) -> Result<SaveOutcome, ShareError> {
    let owner_token = match &input.existing_id {
        Some(id) => owner_store::owner_token(id).await,
        None => None,
    };
    let cloud = account.prepared().await?;
    let shared =
        shared_builds::share_build(&cloud, &input, owner_token.as_deref(), signed_in).await?;
    keep_owner_token(&shared).await;
    Ok(SaveOutcome {
        id: shared.id,
        updated: shared.updated,
        remaining: shared
            .rate_limit
            .map(|limit| (limit.action, limit.remaining)),
    })
}

/// The one-click unlisted short link.
///
/// Mirrors the beta's `quickShareBuild` including the order of its fallbacks, which is the part
/// worth reading twice:
///
/// The cache is one row, and it belongs to the build in the planner: loading or starting a
/// different build forgets it (`owner_store::clear_quick_share`), so that build's copy makes a
/// new row instead of rewriting the link already sent for the last one.
///
/// 1. An unchanged build whose cached row was rendered under the current card template returns
///    the cached URL with **no network call**. That is what makes the button instant on a second
///    press, and what stops a re-copy burning a rate-limit slot.
/// 2. Otherwise the cached row is UPDATED in place — with `visibility` omitted, so a build the
///    user has since made public through the visibility toggle is not silently reverted to
///    unlisted by a re-copy.
/// 3. If that update fails, a fresh row is created — the cached row may have been deleted, or
///    ownership lost. **Except on a rate limit**: retrying as a create would spend a second slot
///    to fail the same way, so that one propagates instead of falling through.
pub async fn quick_share(
    account: &Account,
    build: &CharacterState,
    database: &Db,
    totals: &coh_math::CalculatedTotals,
    author_name: &str,
    signed_in: bool,
) -> Result<String, ShareError> {
    if !signed_in {
        return Err(ShareError::SignInRequired);
    }
    let identity = identity_of(build, database);
    if let Some(missing) = missing_identity(&identity) {
        return Err(ShareError::Cloud(super::CloudError::Refused {
            status: 0,
            message: format!("this build needs {missing} before it can be shared"),
            body: String::new(),
        }));
    }
    // A short link is unlisted: anyone holding it can open the build.
    let envelope = build_envelope(build, database, false).map_err(|reason| {
        ShareError::Cloud(super::CloudError::Refused {
            status: 0,
            message: format!("this build could not be encoded: {reason}"),
            body: String::new(),
        })
    })?;
    let fingerprint = shared_builds::fingerprint_build(&envelope);

    let cached = owner_store::quick_share().await;
    if let Some(cache) = &cached {
        if owner_store::quick_share_hits(cache, &fingerprint, CURRENT_PREVIEW_TEMPLATE_VERSION) {
            return Ok(cache.share_id.clone());
        }
    }

    let name = shared_builds::quick_share_name(
        &build.name,
        &identity.archetype_name,
        &identity.primary_name,
        &identity.secondary_name,
    );
    let preview = capture_preview(build, database, totals).await;

    // The update attempt, when there is a row to update.
    if let Some(cache) = &cached {
        let input = share_input(
            &identity,
            envelope.clone(),
            &name,
            "",
            author_name,
            build.dataset.as_str(),
            Vec::new(),
            // Omitted on purpose — see step 2 above.
            None,
            Some(cache.share_id.clone()),
            preview.clone(),
        );
        match save(account, input, signed_in).await {
            Ok(outcome) => {
                owner_store::remember_quick_share(&QuickShare {
                    share_id: outcome.id.clone(),
                    fingerprint,
                    template_version: Some(CURRENT_PREVIEW_TEMPLATE_VERSION),
                });
                return Ok(outcome.id);
            }
            // A second slot would buy the same refusal.
            Err(ShareError::RateLimited(limited)) => return Err(ShareError::RateLimited(limited)),
            Err(_) => (),
        }
    }

    let input = share_input(
        &identity,
        envelope,
        &name,
        "",
        author_name,
        build.dataset.as_str(),
        Vec::new(),
        Some(BuildVisibility::Unlisted),
        None,
        preview,
    );
    let outcome = save(account, input, signed_in).await?;
    owner_store::remember_quick_share(&QuickShare {
        share_id: outcome.id.clone(),
        fingerprint,
        template_version: Some(CURRENT_PREVIEW_TEMPLATE_VERSION),
    });
    Ok(outcome.id)
}

// ============================================================
// The surface.
// ============================================================

/// Mounted by the shell above both layout roots. Renders nothing while closed.
#[component]
pub fn SaveBuildHost(database: Option<Db>) -> Element {
    let mut open = use_context::<SaveBuildOpen>().0;
    if !open() {
        return rsx! {};
    }
    rsx! {
        Modal {
            title: "Save to the cloud".to_string(),
            size: ModalSize::Md,
            on_close: move |_| open.set(false),
            SaveBuildBody { database }
        }
    }
}

/// One chip as the picker draws it. `blocked` is not `!on` — it is the separate fact that the
/// ten-tag budget is spent, which is why a chip can be off and still untickable.
struct Chip {
    tag: &'static str,
    on: bool,
    blocked: bool,
}

/// A section of chips under its group heading.
struct ChipGroup {
    name: &'static str,
    chips: Vec<Chip>,
}

#[component]
fn SaveBuildBody(database: Option<Db>) -> Element {
    let account = use_context::<Account>();
    let session = use_context::<BuildSession>();
    let totals = use_context::<BuildTotals>().0;
    let mut open = use_context::<SaveBuildOpen>().0;

    let user = account.user();
    let signed_in = user.read().is_some();

    let mut name = use_signal(|| session.build.peek().name.clone());
    let mut description = use_signal(String::new);
    let mut tags = use_signal(String::new);
    // The ticked chips, kept apart from the free-text draft so a chip cannot be half-typed and
    // the counter can be exact before anything is parsed.
    let mut chosen = use_signal(Vec::<String>::new);
    // Anonymous saves are forced public by the server — there is no persistent identity for an
    // anonymous user to reclaim a private link with — so the default only offers the choice it
    // can honour.
    let mut visibility = use_signal(|| match signed_in {
        true => BuildVisibility::Unlisted,
        false => BuildVisibility::Public,
    });
    // The last choice made here, restored once the async read lands — unless the user has
    // already clicked one, which must not be overwritten by a read that arrived late.
    let mut picked_visibility = use_signal(|| false);
    // The build's vault portrait address, the box it is pasted into, and whether the user has
    // changed it here (then a row read landing late must not put the old one back).
    let mut portrait = use_signal(|| None::<String>);
    let mut portrait_paste = use_signal(String::new);
    let mut picked_portrait = use_signal(|| false);
    let mut finding = use_signal(|| false);
    let mut portrait_refusal = use_signal(|| None::<String>);

    // The saved row this build came from or was last saved as. Read once, at open: a save below
    // relinks the build, and the form must not re-seed itself from the row it just wrote.
    let linked = use_hook(|| session.build.peek().library_id.clone());
    // That row as the server has it now: `None` while reading, `Some(None)` for a link the
    // server no longer answers (the row was deleted), which falls back to a plain save.
    let mut row = use_signal(|| None::<Option<SharedBuildSummary>>);
    use_hook({
        let account = account.clone();
        let linked = linked.clone();
        let opened_name = session.build.peek().name.clone();
        move || {
            let Some(id) = linked else {
                return;
            };
            spawn(async move {
                let found = match account.prepared().await {
                    Ok(cloud) => shared_builds::get_shared_build(&cloud, &id)
                        .await
                        .ok()
                        .flatten()
                        .map(|shared| shared.summary),
                    Err(_) => None,
                };
                if let Some(found) = &found {
                    // The server overwrites every metadata column on an update, so a blank
                    // field here would wipe the saved one. Seeded only while the form is still
                    // as it opened, so a read that lands late can't undo the user's typing.
                    let untouched = *name.peek() == opened_name
                        && description.peek().is_empty()
                        && tags.peek().is_empty()
                        && chosen.peek().is_empty();
                    if untouched {
                        let (chips, typed) = split_tags(&found.tags);
                        name.set(found.name.clone());
                        description.set(found.description.clone());
                        chosen.set(chips);
                        tags.set(typed);
                    }
                    if !picked_visibility() {
                        visibility.set(found.visibility);
                    }
                    if !picked_portrait() {
                        portrait.set(found.portrait_url.clone());
                    }
                }
                row.set(Some(found));
            });
        }
    });
    let is_linked = linked.is_some();
    use_hook(move || {
        // A linked build shows its row's visibility instead of the last one picked here.
        if signed_in && !is_linked {
            spawn(async move {
                if let Some(remembered) = owner_store::save_visibility().await {
                    if !picked_visibility() {
                        visibility.set(remembered);
                    }
                }
            });
        }
    });
    let mut saving = use_signal(|| false);
    let mut outcome = use_signal(|| None::<SaveOutcome>);
    let mut refusal = use_signal(|| None::<String>);
    let mut copied = use_signal(|| false);

    let Some(database) = database else {
        return rsx! {
            div { class: "load-state", "Loading the dataset…" }
        };
    };

    let identity = identity_of(&session.build.read(), &database);
    let blocked = missing_identity(&identity);

    // What the save would actually send, computed here so the counter and the chips agree with
    // it rather than each counting their own half. A tag TYPED into the free-text box lights its
    // chip through this, which is the whole reason the combined list is what gets asked.
    let picked = combine_tags(&chosen.read(), &tags.read());
    let used = picked.len();
    let at_cap = used >= tag_vocab::MAX_TAGS;
    let chip_rows: Vec<ChipGroup> = tag_vocab::GROUPS
        .iter()
        .map(|group| ChipGroup {
            name: group.name,
            chips: group
                .tags
                .iter()
                .copied()
                .map(|tag| {
                    let on = picked.iter().any(|kept| kept.eq_ignore_ascii_case(tag));
                    Chip {
                        tag,
                        on,
                        blocked: at_cap && !on,
                    }
                })
                .collect(),
        })
        .collect();
    let mut toggle = move |tag: &'static str| {
        let mut list = chosen.write();
        match list.iter().position(|kept| kept.eq_ignore_ascii_case(tag)) {
            Some(at) => {
                list.remove(at);
            }
            None => list.push(tag.to_string()),
        }
    };

    let reading = is_linked && row.read().is_none();
    let updating = row.read().clone().flatten().map(|row| row.name);
    let gone = matches!(*row.read(), Some(None));

    let find = {
        let account = account.clone();
        move || {
            let account = account.clone();
            let text = portrait_paste.peek().clone();
            if finding() {
                return;
            }
            spawn(async move {
                finding.set(true);
                portrait_refusal.set(None);
                match super::portrait::find_portrait(&account, &text).await {
                    Ok(url) => {
                        portrait.set(Some(url));
                        picked_portrait.set(true);
                        portrait_paste.set(String::new());
                    }
                    Err(reason) => portrait_refusal.set(Some(reason)),
                }
                finding.set(false);
            });
        }
    };

    let hint = shared_builds::rate_limit_hint(RateLimitAction::for_requested(Some(visibility())));

    let save = {
        let database = database.clone();
        let account = account.clone();
        let identity = identity.clone();
        move |as_new: bool| {
            let database = database.clone();
            let account = account.clone();
            let identity = identity.clone();
            async move {
                if saving() {
                    return;
                }
                saving.set(true);
                refusal.set(None);
                let build = session.build.peek().clone();
                let computed = totals.peek().clone();
                let envelope = match build_envelope(&build, &database, keeps_progress(visibility()))
                {
                    Ok(envelope) => envelope,
                    Err(reason) => {
                        refusal.set(Some(format!("This build could not be encoded: {reason}")));
                        saving.set(false);
                        return;
                    }
                };
                let preview = capture_preview(&build, &database, &computed).await;
                let author = user
                    .peek()
                    .as_ref()
                    .and_then(|u| u.public_name())
                    .unwrap_or_default();
                let target = match as_new {
                    true => None,
                    false => row.peek().clone().flatten(),
                };
                let mut input = share_input(
                    &identity,
                    envelope,
                    &name.peek().clone(),
                    &description.peek().clone(),
                    &author,
                    build.dataset.as_str(),
                    combine_tags(&chosen.peek().clone(), &tags.peek().clone()),
                    sent_visibility(visibility(), target.as_ref()),
                    target.map(|target| target.id),
                    preview,
                );
                // Always stated: the form was seeded from the row, and a copy carries it too.
                input.portrait = shared_builds::PortraitChange::Set(portrait.peek().clone());
                match save(&account, input, signed_in).await {
                    Ok(saved) => {
                        // The next save of this build updates the row this one wrote.
                        session.link_library(saved.id.clone());
                        outcome.set(Some(saved));
                    }
                    Err(error) => refusal.set(Some(error.to_string())),
                }
                saving.set(false);
            }
        }
    };

    // The saved state replaces the form: the act is done, and what the user wants now is the
    // link. Re-saving would create a second row, so the surface does not offer it.
    if let Some(saved) = outcome() {
        let id = saved.id.clone();
        return rsx! {
            div { class: "sb-save",
                p { class: "sb-save__done",
                    if saved.updated { "Your build was updated." } else { "Your build is saved." }
                }
                if let Some((action, remaining)) = saved.remaining {
                    p { class: "sb-save__quota",
                        "{remaining} more {action.label()} this hour."
                    }
                }
                div { class: "sb-detail__actions",
                    button {
                        class: "seg is-primary",
                        r#type: "button",
                        onclick: {
                            let id = id.clone();
                            move |_| {
                                let id = id.clone();
                                async move {
                                    match super::browser::copy_url(&id).await {
                                        Ok(()) => copied.set(true),
                                        Err(reason) => refusal.set(Some(reason)),
                                    }
                                }
                            }
                        },
                        if copied() { "Copied!" } else { "Copy link" }
                    }
                    button {
                        class: "seg",
                        r#type: "button",
                        onclick: move |_| open.set(false),
                        "Done"
                    }
                }
                if let Some(reason) = refusal() {
                    p { class: "sb-save__error", "{reason}" }
                }
            }
        };
    }

    rsx! {
        div { class: "sb-save",
            if let Some(missing) = blocked {
                p { class: "sb-save__error",
                    "This build needs {missing} before it can be shared."
                }
            }
            label { class: "field-label", "Name" }
            input {
                class: "sb-save__input",
                value: "{name}",
                oninput: move |e| name.set(e.value()),
                placeholder: "What should this build be called?",
            }
            label { class: "field-label", "Description" }
            textarea {
                class: "sb-save__input sb-save__input--area",
                value: "{description}",
                oninput: move |e| description.set(e.value()),
                placeholder: "What is it for? How is it played?",
            }
            label { class: "field-label", "Portrait" }
            div { class: "sb-portrait",
                if let Some(url) = portrait() {
                    img { class: "sb-portrait__img", src: "{url}", alt: "This build's portrait" }
                }
                div { class: "sb-portrait__side",
                    div { class: "sb-portrait__find",
                        input {
                            class: "sb-save__input",
                            value: "{portrait_paste}",
                            oninput: move |e| portrait_paste.set(e.value()),
                            onkeydown: {
                                let find = find.clone();
                                move |e: KeyboardEvent| {
                                    if e.key() == Key::Enter {
                                        find();
                                    }
                                }
                            },
                            placeholder: "Paste your vault character link",
                        }
                        button {
                            class: "seg",
                            r#type: "button",
                            disabled: finding() || portrait_paste().trim().is_empty(),
                            onclick: {
                                let find = find.clone();
                                move |_| find()
                            },
                            if finding() {
                                "Finding…"
                            } else if portrait().is_some() {
                                "Change"
                            } else {
                                "Add"
                            }
                        }
                        if portrait().is_some() {
                            button {
                                class: "seg",
                                r#type: "button",
                                onclick: move |_| {
                                    portrait.set(None);
                                    picked_portrait.set(true);
                                    portrait_refusal.set(None);
                                },
                                "Remove"
                            }
                        }
                    }
                    p { class: "sb-save__hint",
                        "Your character's page on the Homecoming Vault, or the portrait picture's own address."
                    }
                    if let Some(reason) = portrait_refusal() {
                        p { class: "sb-save__error", "{reason}" }
                    }
                }
            }
            label { class: "field-label", "Tags" }
            div { class: "sb-tagpick",
                for group in chip_rows {
                    div { key: "{group.name}", class: "sb-tagpick__group",
                        span { class: "sb-tagpick__name", "{group.name}" }
                        div { class: "sb-tagpick__chips",
                            for chip in group.chips {
                                button {
                                    key: "{chip.tag}",
                                    class: if chip.on { "sb-chip is-on" } else { "sb-chip" },
                                    r#type: "button",
                                    // A chip that silently did nothing at the cap would read as
                                    // broken, so the refusal is drawn and says why.
                                    disabled: chip.blocked,
                                    title: if chip.blocked {
                                        "Ten tags is all the server keeps — untick one first"
                                    } else { "" },
                                    onclick: move |_| toggle(chip.tag),
                                    "{chip.tag}"
                                }
                            }
                        }
                    }
                }
            }
            input {
                class: "sb-save__input",
                value: "{tags}",
                oninput: move |e| tags.set(e.value()),
                placeholder: "Anything else you want, separated with commas.",
            }
            p { class: "sb-save__hint",
                "{used} of {tag_vocab::MAX_TAGS} tags."
                if at_cap { " Untick one to add another." }
            }

            label { class: "field-label", "Who can see it" }
            div { class: "sb-save__choice",
                for (option, label, why) in [
                    (BuildVisibility::Public, "Public", "Listed in the build browser and readable by anyone."),
                    (BuildVisibility::Unlisted, "Unlisted", "Readable by anyone with the link; never listed."),
                    (BuildVisibility::Private, "Private", "Only you, on this account."),
                ] {
                    button {
                        key: "{label}",
                        class: if visibility() == option { "seg active" } else { "seg" },
                        r#type: "button",
                        // The server forces an anonymous save public, so the choice is shown
                        // disabled with its reason rather than offered and then overridden.
                        disabled: !signed_in && option != BuildVisibility::Public,
                        title: if !signed_in && option != BuildVisibility::Public {
                            "Sign in to save a build that is not public"
                        } else { why },
                        onclick: move |_| {
                            visibility.set(option);
                            picked_visibility.set(true);
                            owner_store::remember_save_visibility(option);
                        },
                        "{label}"
                    }
                }
            }
            p { class: "sb-save__hint", "{hint}" }

            if let Some(saved_as) = &updating {
                p { class: "sb-save__hint",
                    "This build is saved in My Builds as “{saved_as}”. Update it, or save a "
                    "separate copy."
                }
            }
            if gone {
                p { class: "sb-save__hint",
                    "The saved build this was opened from is gone, so this saves a new one."
                }
            }
            if let Some(reason) = refusal() {
                p { class: "sb-save__error", "{reason}" }
            }

            div { class: "sb-detail__actions",
                button {
                    class: "seg",
                    r#type: "button",
                    onclick: move |_| open.set(false),
                    "Cancel"
                }
                if updating.is_some() {
                    button {
                        class: "seg",
                        r#type: "button",
                        disabled: saving() || blocked.is_some(),
                        onclick: {
                            let save = save.clone();
                            move |_| save(true)
                        },
                        "Save as new copy"
                    }
                }
                button {
                    class: "seg is-primary",
                    r#type: "button",
                    // A click before the row is read would mint the duplicate this exists to stop.
                    disabled: saving() || blocked.is_some() || reading,
                    onclick: move |_| save(false),
                    if saving() {
                        "Saving…"
                    } else if reading {
                        "Finding your saved build…"
                    } else if updating.is_some() {
                        "Update saved build"
                    } else {
                        "Save"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(visibility: &str) -> SharedBuildSummary {
        serde_json::from_value(serde_json::json!({
            "id": "row-1", "name": "Saved", "archetype": "", "archetype_name": "",
            "primary_set": "", "primary_name": "", "secondary_set": "", "secondary_name": "",
            "level": 50, "created_at": "", "updated_at": "", "visibility": visibility,
        }))
        .unwrap()
    }

    // An update that restated the dialog's visibility would undo a toggle made in My Builds
    // since the dialog opened, and would ask the server to publish on a token holder's behalf.
    #[test]
    fn an_update_leaves_visibility_alone_unless_it_was_changed_here() {
        let private = row("private");
        assert_eq!(
            sent_visibility(BuildVisibility::Private, Some(&private)),
            None
        );
        assert_eq!(
            sent_visibility(BuildVisibility::Public, Some(&private)),
            Some(BuildVisibility::Public)
        );
        assert_eq!(
            sent_visibility(BuildVisibility::Private, None),
            Some(BuildVisibility::Private)
        );
    }

    // The server overwrites every tag on an update, so a tag the form can't show is one the
    // update deletes.
    #[test]
    fn saved_tags_go_back_where_they_were_entered() {
        let saved = [
            "dps".to_string(),
            "my farm".to_string(),
            "Complete".to_string(),
        ];
        let (chips, typed) = split_tags(&saved);
        assert_eq!(chips, ["DPS", "Complete"]);
        assert_eq!(typed, "my farm");
        assert_eq!(combine_tags(&chips, &typed).len(), saved.len());
    }

    // Only a private row is the owner's alone, so only it carries what they have bought.
    #[test]
    fn only_a_private_save_carries_the_shopping_progress() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/homecoming/bundle.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        let database = Db(std::sync::Arc::new(
            coh_data::PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads"),
        ));
        let mut build = CharacterState::empty(coh_data::DatasetId::Homecoming);
        build
            .shopping_acquired
            .insert("S_DetailedReports".into(), 2);

        for visibility in [
            BuildVisibility::Private,
            BuildVisibility::Unlisted,
            BuildVisibility::Public,
        ] {
            let envelope =
                build_envelope(&build, &database, keeps_progress(visibility)).expect("encodes");
            assert_eq!(
                envelope["build"].get("progress").is_some(),
                visibility == BuildVisibility::Private,
                "{visibility:?}"
            );
        }
    }
}
