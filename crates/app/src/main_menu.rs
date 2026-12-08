//! The main menu — the ☰ at the head of the header, and the app's answer to "what does this
//! thing do, and how is it set up".
//!
//! **The order is by consequence, not by category**: a reader scanning down passes from
//! "destroys work" to "harmless" exactly once, and three short menus keep that walk short
//! (`main-menu-1`, `main-menu-2`).
//!
//! What is not built is drawn disabled with its reason, the convention [`crate::build_io`]'s own
//! unbuilt entries follow: a silently missing row answers "what can this app do" wrongly.
//!
//! The entries live where their flows do — [`crate::build_io`] owns the file acts,
//! [`crate::export_image`] the image — and this module owns only their order and the
//! preferences. Composition, not implementation: a menu that reimplemented its own entries would
//! be a second place for each act to be subtly different.

use crate::shell::RuleOfFiveAlert;
use crate::theme;
use coh_data::DatasetId;
use dioxus::prelude::*;
// Not in `dioxus::prelude`, which re-exports `spawn` and stops there. `spawn_forever` runs its
// future on `ScopeId::ROOT`, which is what the two account rows below need (`main-menu-3`).
use dioxus::core::spawn_forever;

/// The File menu's rows: the account, the acts that replace the build, then the acts that hand it
/// over — ordered by consequence (`main-menu-1`), and split from ☰ into three menus
/// (`main-menu-2`).
///
/// A component rather than inline markup because it is composed twice: the desktop header's
/// popovers and the mobile nav's More sheet, where a row of three menus would cost more than a
/// scroll does.
#[allow(non_snake_case)]
#[component]
fn FileEntries(
    /// `None` while the bundle loads. The acts that need definitions — encoding a build,
    /// resolving an opened one, drawing an image of it — say so rather than pretending.
    database: Option<crate::shell::Db>,
    /// The fork on screen. Opening a file authored on another fork is a dataset switch before
    /// it is an import, so the file entries write this too.
    dataset: Signal<DatasetId>,
) -> Element {
    rsx! {
        AccountEntries {}
        div { class: "main-menu__hair" }

        // The build: create, find, import, save, share — ordered by consequence.
        crate::build_io::NewBuildEntry { dataset }
        MyBuildsEntry {}
        BrowseBuildsEntry {}

        span { class: "main-menu__group-label", "Import" }
        crate::build_io::OpenFileEntry { database: database.clone(), dataset }
        crate::build_io::PasteBuildEntry {}

        span { class: "main-menu__group-label", "Save" }
        crate::build_io::SaveToCloudEntry { database: database.clone() }
        crate::build_io::SaveFileEntry { database: database.clone() }

        // Export: this build as other tools read it — Mids, the game's own menu. A .skif is
        // "Save to file…" above, so it has no row here.
        span { class: "main-menu__group-label", "Export" }
        crate::build_io::ExportMidsEntry { database: database.clone() }
        crate::build_io::PopmenuEntry { database: database.clone() }

        span { class: "main-menu__group-label", "Share" }
        crate::build_io::CopyShortLinkEntry { database: database.clone() }
        crate::build_io::CopyLiveLinkEntry { database: database.clone() }
        crate::build_io::ShareToForumEntry { database: database.clone() }
        crate::build_io::PrintEntry { database: database.clone() }
        crate::export_image::ExportImageEntry { database }
    }
}

/// Set-and-forget choices. None of them changes a build, which is why they are not in File.
///
/// Dataset is not here: it decides which game the build is a build of, so it sits in the
/// identity panel (`main-menu-1`).
#[allow(non_snake_case)]
#[component]
fn PreferenceEntries() -> Element {
    rsx! {
        div { class: "options-group",
            span { class: "field-label", "Theme" }
            ThemeSwitcher {}
        }
        div { class: "options-group",
            span { class: "field-label", "Alerts" }
            RuleOfFiveAlertToggle {}
            IgnoreMezResistanceToggle {}
            HitChanceAlertToggle {}
        }
        div { class: "options-group",
            span { class: "field-label", "Powers" }
            ShowSlotLevelsToggle {}
            ShowProcPotentialToggle {}
            PowerTooltipToggle {}
        }
        div { class: "options-group",
            span { class: "field-label", "UI scale" }
            UiScaleControl {}
            PinReadoutsToggle {}
        }
        div { class: "options-group",
            span { class: "field-label", "Privacy" }
            CrashReportingToggle {}
        }
    }
}

/// The app talking about itself. Neither a file act nor a preference, which is the whole reason
/// this is a third menu rather than a tail on one of the other two.
#[allow(non_snake_case)]
#[component]
fn AboutEntries() -> Element {
    rsx! {
        HelpEntry {}
        WhatsNewEntry {}
        FeedbackEntry {}
        ChangelogEntry {}
        AboutEntry {}
        DiscordEntry {}
        DesktopDownloadEntry {}
        crate::paragon_radios::GameEntry {}
        PiggWranglerEntry {}
        CostumeBrowserEntry {}
        DonateEntry {}
    }
}

/// What the app does to a build as a *file*, plus the account that can hold one.
#[allow(non_snake_case)]
#[component]
pub fn FileMenu(database: Option<crate::shell::Db>, dataset: Signal<DatasetId>) -> Element {
    rsx! {
        crate::popover::Popover {
            label: "File".to_string(),
            title: "File".to_string(),
            modifier: "popover--menu".to_string(),
            div { class: "main-menu", FileEntries { database, dataset } }
        }
    }
}

/// Every preference that changes nothing about the build.
#[allow(non_snake_case)]
#[component]
pub fn OptionsMenu() -> Element {
    rsx! {
        crate::popover::Popover {
            label: "Options".to_string(),
            title: "Options".to_string(),
            modifier: "popover--menu-end".to_string(),
            div { class: "main-menu", PreferenceEntries {} }
        }
    }
}

/// Help, feedback, what changed, what this is, and how to support it.
#[allow(non_snake_case)]
#[component]
pub fn HelpMenu() -> Element {
    rsx! {
        crate::popover::Popover {
            label: "Help".to_string(),
            title: "Help".to_string(),
            modifier: "popover--menu-end".to_string(),
            div { class: "main-menu", AboutEntries {} }
        }
    }
}

/// The shared-builds browser's door (`main-menu-4`). Anonymous-reachable, and not target-gated:
/// the desktop build reaches Supabase too, and an unconfigured build fails visibly rather than
/// drawing a dead row.
#[component]
fn BrowseBuildsEntry() -> Element {
    let mut browser = use_context::<crate::cloud::browser::BrowserOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                browser.set(Some(crate::cloud::browser::BrowserTarget::Browse));
                menu.set(false);
            },
            span { class: "main-menu__label", "Browse builds…" }
        }
    }
}

/// A direct door to the vault tab of the same browser. Shown signed out too: the tab then
/// explains that there is no account to list, and still offers the reclaim box.
#[component]
fn MyBuildsEntry() -> Element {
    let mut browser = use_context::<crate::cloud::browser::BrowserOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                browser.set(Some(crate::cloud::browser::BrowserTarget::Mine));
                menu.set(false);
            },
            span { class: "main-menu__label", "My builds…" }
        }
    }
}

/// Sign in, or the name of whoever already is.
///
/// One component for both states because they are one row's worth of the same question; signed
/// out, the provider is the choice, so each provider is its own row (`main-menu-4`).
///
/// It reads [`crate::cloud::account::Account`]'s user signal, which the `TOKEN_REFRESHED` swallow
/// exists to keep quiet — a menu that remounted on every token rotation is the harmless end of
/// that defect.
#[component]
fn AccountEntries() -> Element {
    let account = use_context::<crate::cloud::account::Account>();
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;
    let user = account.user();

    if let Some(signed_in) = user.read().clone() {
        // This is the drawing surface, so it supplies the fallback — `identity` leaves an
        // absent name absent.
        let name = signed_in
            .display_name
            .unwrap_or_else(|| "Account".to_string());
        return rsx! {
            button {
                class: "main-menu__item",
                r#type: "button",
                onclick: {
                    let account = account.clone();
                    move |_| {
                        let account = account.clone();
                        // On the root scope, because a dismissal unmounts this row and would
                        // drop the sign-out mid-request: what a cancel costs is everything after
                        // it — `SignedOut` unpublished, the quick-share tokens and favourites
                        // cache unemptied, `SessionManager::forget` never reached, so the stored
                        // session outlives the process (`main-menu-3`).
                        spawn_forever(async move {
                            account.sign_out().await;
                        });
                        // Last, and free here: the root scope owns the future, so the close
                        // cannot cancel it.
                        menu.set(false);
                    }
                },
                span { class: "main-menu__label", "Sign out" }
                span { class: "main-menu__hint", "Signed in as {name}" }
            }
            ProfileEntry {}
        };
    }

    rsx! {
        span { class: "main-menu__group-label", "Sign in" }
        span { class: "main-menu__hint", "Share builds, claim an author handle, create short links" }
        for provider in crate::cloud::oauth::PROVIDERS {
            button {
                key: "{provider.id()}",
                class: "main-menu__item",
                r#type: "button",
                onclick: {
                    let account = account.clone();
                    move |_| {
                        let account = account.clone();
                        // **On the root scope: a dismissal would otherwise cancel the whole
                        // wait.** A Dioxus scope cancels the futures its handlers return, and this
                        // row sits in a popover dismissed by a click anywhere outside it — the
                        // click back onto the app after the browser took the foreground, the one
                        // a user is most likely to make. It would fail silently too:
                        // `desktop_signin::sign_in` reports through `Account::refuse` inside the
                        // dropped future (`main-menu-3`).
                        spawn_forever(async move {
                            // The one target split left in this menu: the web build's sign-in IS a
                            // page load, while the desktop window is a webview at
                            // `dioxus://index.html` and would navigate itself — so
                            // `crate::desktop_signin` catches the answer on a loopback port.
                            // `cfg!` rather than `#[cfg]` keeps both arms type-checked together.
                            if cfg!(target_arch = "wasm32") {
                                account.sign_in(provider).await;
                            } else {
                                crate::desktop_signin::sign_in(&account, provider).await;
                            }
                        });
                        // First, and free — see the sign-out row on ownership. A row that sends
                        // the user to a browser window should get out of the way rather than
                        // stand over a five-minute wait.
                        menu.set(false);
                    }
                },
                span { class: "main-menu__label", "with {provider.label()}" }
            }
        }
    }
}

/// Edit the public profile behind the name every shared build is signed with (`main-menu-4`).
///
/// Signed-in only, and absent rather than disabled when signed out — for [`ClaimBuildsEntry`]'s
/// reason inverted: a signed-out user *can* act on this, by signing in, and the rows that offer
/// exactly that are the ones this replaces.
#[component]
fn ProfileEntry() -> Element {
    let mut open = use_context::<crate::cloud::profile::ProfileOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;
    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                open.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Profile…" }
        }
    }
}

/// Opens the delete-account confirmation. Last of the signed-in rows, away from Sign out.
#[component]
fn DeleteAccountEntry() -> Element {
    let mut open = use_context::<crate::cloud::delete_account::DeleteAccountOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;
    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                open.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Delete account…" }
        }
    }
}

/// Attach the builds this browser shared anonymously to the account now signed in
/// (`main-menu-4`).
///
/// A deliberate act, not something sign-in does on its own: claiming rewrites who owns a row, and
/// a sign-in that silently reassigned every anonymous build on a shared browser would be a
/// surprise with no undo.
///
/// Absent, not disabled, when this browser holds no owner tokens — a disabled row states an option
/// the user could take if something changed, and there is nothing they could do to make this one
/// apply. Every other unavailable row here is disabled-with-a-reason because that reason is
/// actionable.
#[component]
fn ClaimBuildsEntry() -> Element {
    let account = use_context::<crate::cloud::account::Account>();
    let mut working = use_signal(|| false);
    let mut claimed = use_signal(|| None::<usize>);

    // Read once per menu open; a resource because the read goes through the document.
    let tokens = use_resource(|| async { crate::cloud::owner_store::owner_tokens().await });

    let held = match &*tokens.read_unchecked() {
        Some(tokens) => tokens.clone(),
        None => return rsx! {},
    };
    if held.is_empty() {
        return rsx! {};
    }
    let count = held.len();

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            disabled: working() || claimed().is_some(),
            onclick: {
                let account = account.clone();
                move |_| {
                    let account = account.clone();
                    let held = held.clone();
                    async move {
                        working.set(true);
                        let outcome = match account.prepared().await {
                            Err(e) => Err(crate::cloud::shared_builds::ShareError::Cloud(e)),
                            Ok(cloud) => {
                                crate::cloud::shared_builds::claim_builds(&cloud, &held, true).await
                            }
                        };
                        match outcome {
                            Ok(result) => claimed.set(Some(result.claimed.len())),
                            Err(reason) => {
                                account.refuse("Claim your anonymous builds", reason.to_string())
                            }
                        }
                        working.set(false);
                        // The menu stays open: this future writes `working` and `claimed`, which
                        // are this scope's signals, so it cannot move to the root — and leaving
                        // it open puts the result where the user is looking (`main-menu-3`).
                    }
                }
            },
            span { class: "main-menu__label",
                if working() {
                    "Claiming…"
                } else if let Some(done) = claimed() {
                    "Claimed {done}"
                } else if count == 1 {
                    "Claim 1 anonymous build"
                } else {
                    "Claim {count} anonymous builds"
                }
            }

        }
    }
}

/// The guide. Raises [`crate::help::HelpOpen`] like the footer's Help button, because one guide
/// reached two ways is why the flag lives at the shell root — a signal owned by whichever surface
/// was built first would leave the other raising something nothing reads.
#[component]
fn HelpEntry() -> Element {
    let mut help = use_context::<crate::help::HelpOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                help.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Help" }
            span { class: "main-menu__hint", "What each part of the planner is for" }
        }
    }
}

/// The release notes the first-visit welcome carries. The quickbar's ✦ raises the same flag;
/// this row is its door on a phone, where the quickbar is not drawn.
#[component]
fn WhatsNewEntry() -> Element {
    let mut whats_new = use_context::<crate::app_info::WelcomeOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                whats_new.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "What's new" }
            span { class: "main-menu__hint", "The latest changes, as the welcome shows them" }
        }
    }
}

/// The report form (`main-menu-4`). Same shape as [`HelpEntry`] above and for the same reason:
/// the quickbar's Feedback button raises this flag too, so neither door owns it.
///
/// Beside Help rather than under the file acts because that is what it is — a thing the app does
/// about itself. A reader who has just failed to find what they wanted is one row away.
#[component]
fn FeedbackEntry() -> Element {
    let mut feedback = use_context::<crate::feedback::FeedbackOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                feedback.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Send feedback…" }
            span { class: "main-menu__hint", "Report a bug, or ask for something" }
        }
    }
}

/// The rebuild's own history — what 1.0.0 shipped. Its content is curated in
/// [`crate::app_info`], written against this code, never the beta's git log.
#[component]
fn ChangelogEntry() -> Element {
    let mut changelog = use_context::<crate::app_info::ChangelogOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                changelog.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Changelog" }
            span { class: "main-menu__hint", "What 1.0.0 shipped" }
        }
    }
}

/// What this rebuild is and where its data comes from — the beta's About was the
/// original author's personal note, so the row answers a different question here.
#[component]
fn AboutEntry() -> Element {
    let mut about = use_context::<crate::app_info::AboutOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                about.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "About" }
            span { class: "main-menu__hint", "What this rebuild is, and where its data comes from" }
        }
    }
}

/// The community invite, opened outside the app. The quickbar's Discord mark is the other door;
/// on a phone this is the only one.
#[component]
fn DiscordEntry() -> Element {
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                crate::app_actions::open_external(crate::app_actions::DISCORD_INVITE_URL);
                menu.set(false);
            },
            span { class: "main-menu__label", "Join the Discord" }
            span { class: "main-menu__hint", "Questions, builds, and what is coming next" }
        }
    }
}

/// Where the desktop builds are downloaded. Web only: the desktop app is already the thing. On a
/// touch screen app.css hides it, since a phone cannot run any of the downloads.
#[component]
fn DesktopDownloadEntry() -> Element {
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    if cfg!(not(target_arch = "wasm32")) {
        return rsx! {};
    }
    rsx! {
        button {
            class: "main-menu__item main-menu__item--desktop-download",
            r#type: "button",
            onclick: move |_| {
                crate::app_actions::open_external(crate::app_actions::DESKTOP_RELEASES_URL);
                menu.set(false);
            },
            span { class: "main-menu__label", "Get the desktop app" }
            span { class: "main-menu__hint", "Windows, macOS and Linux downloads" }
        }
    }
}

/// Pigg Wrangler's door: a plain link, since it is a page of its own. Leaving the planner loses
/// nothing because the build is already in storage. Web only, and hidden on touch screens
/// (app.css) like the download row: the page needs a computer with the game installed.
#[component]
fn PiggWranglerEntry() -> Element {
    if cfg!(not(target_arch = "wasm32")) {
        return rsx! {};
    }
    rsx! {
        a {
            class: "main-menu__item main-menu__item--pigg-wrangler",
            href: crate::pigg_wrangler::PATH,
            span { class: "main-menu__label", "Pigg Wrangler" }
            span { class: "main-menu__hint",
                "Browse data and save artwork and other assets from your CoH install"
            }
        }
    }
}

/// Link to the Costume Browser; hidden on touch screens, since it needs the game installed.
#[component]
fn CostumeBrowserEntry() -> Element {
    if cfg!(not(target_arch = "wasm32")) || !crate::costume_browser::ENABLED {
        return rsx! {};
    }
    rsx! {
        a {
            class: "main-menu__item main-menu__item--costume-browser",
            href: crate::costume_browser::PATH,
            span { class: "main-menu__label", "Costume Browser" }
            span { class: "main-menu__hint",
                "Search and view every costume part from your game install"
            }
        }
    }
}

/// The in-app donation flow. The beta's sat in the footer's floating actions; those are
/// their own unbuilt item, so the entry sits where the app's other app-level acts do.
#[component]
fn DonateEntry() -> Element {
    let mut donate = use_context::<crate::app_info::DonateOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;

    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                donate.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Support Sidekick" }
            span { class: "main-menu__hint", "Buy the planner's author a coffee" }
        }
    }
}

#[component]
fn ThemeSwitcher() -> Element {
    let manifest = match theme::manifest() {
        Ok(m) => m,
        Err(e) => {
            return rsx! {
                nav { class: "theme-switcher",
                    span { class: "load-state error", "{e}" }
                }
            }
        }
    };
    // Which theme is on. The theme lives on `<html data-theme>` and nowhere in Rust state, so the
    // switcher reads it back from the document when it mounts and tracks it locally from then
    // on. With ten themes a row of buttons that does not say which one is on is a guessing game.
    let mut current = use_signal(|| None::<String>);
    use_future(move || async move {
        if let Ok(value) =
            document::eval("return document.documentElement.dataset.theme || null;").await
        {
            if let Some(id) = value.as_str() {
                current.set(Some(id.to_string()));
            }
        }
    });
    rsx! {
        nav { class: "theme-switcher",
            for t in &manifest.themes {
                button {
                    class: if current.read().as_deref() == Some(t.id.as_str()) { "seg active" } else { "seg" },
                    "aria-pressed": current.read().as_deref() == Some(t.id.as_str()),
                    title: "{t.tagline}",
                    onclick: {
                        let id = t.id.clone();
                        move |_| {
                            theme::apply_theme(&id);
                            current.set(Some(id.clone()));
                        }
                    },
                    span {
                        class: "swatch",
                        style: "background: {t.swatch.accent};",
                    }
                    "{t.label}"
                }
            }
        }
    }
}

/// The permanent off switch for the shell's Rule-of-5 banner — the beta's "Bonus Cap Alert"
/// setting. Distinct from the banner's own ✕, which is a dismissal until reload; a preference
/// that could only be expressed by dismissing would have to be re-expressed every session.
#[component]
fn RuleOfFiveAlertToggle() -> Element {
    let alert = use_context::<RuleOfFiveAlert>();
    let mut enabled = alert.enabled;
    rsx! {
        label { class: "options-check",
            input {
                r#type: "checkbox",
                checked: enabled(),
                onchange: move |evt| enabled.set(evt.checked()),
            }
            "Warn when a set bonus is over the Rule of 5"
        }
    }
}

/// Skip mez and repel resistance in the Rule-of-5 warnings. Builds pile it up past five while chasing
/// other bonuses, and a warning that always fires gets ignored along with the ones that matter.
#[component]
fn IgnoreMezResistanceToggle() -> Element {
    let alert = use_context::<RuleOfFiveAlert>();
    let mut ignore = alert.ignore_mez_resistance;
    rsx! {
        label { class: "options-check",
            input {
                r#type: "checkbox",
                checked: ignore(),
                onchange: move |evt| ignore.set(evt.checked()),
            }
            "Don't warn about Mez or Repel Resistance"
        }
    }
}

/// Badge every picked power under the 95% hit cap at the combat panel's target level.
#[component]
fn HitChanceAlertToggle() -> Element {
    let mut enabled = use_context::<crate::panels::powers::HitChanceAlert>().0;
    rsx! {
        label { class: "options-check",
            input {
                r#type: "checkbox",
                checked: enabled(),
                onchange: move |evt| enabled.set(evt.checked()),
            }
            "Mark powers under 95% to hit the target level"
        }
    }
}

/// Whether each slot shows the level it was added at. The levels are kept either way; this
/// only decides whether the powers panel draws them.
#[component]
fn ShowSlotLevelsToggle() -> Element {
    let mut shown = use_context::<crate::panels::powers::ShowSlotLevels>().0;
    rsx! {
        label { class: "options-check",
            input {
                r#type: "checkbox",
                checked: shown(),
                onchange: move |evt| shown.set(evt.checked()),
            }
            "Show the level each slot is added at"
        }
    }
}

/// Whether powers that are unusually good proc vehicles wear a badge beside their name.
#[component]
fn ShowProcPotentialToggle() -> Element {
    let mut shown = use_context::<crate::panels::powers::ShowProcPotential>().0;
    rsx! {
        label {
            class: "options-check",
            title: "Badge powers where every slot could hold a proc at the 90% chance ceiling, \
                    at the power's base recharge",
            input {
                r#type: "checkbox",
                checked: shown(),
                onchange: move |evt| shown.set(evt.checked()),
            }
            "Show proc potential badges"
        }
    }
}

/// Whether hovering a power shows its stats in a card beside the pointer (the beta's Info
/// panel "Tooltips" switch).
#[component]
fn PowerTooltipToggle() -> Element {
    let mut enabled = use_context::<crate::power_tooltip::PowerTooltipEnabled>().0;
    rsx! {
        label {
            class: "options-check",
            title: "Hold Shift over a power to pin its card and compare it with the next one",
            input {
                r#type: "checkbox",
                checked: enabled(),
                onchange: move |evt| enabled.set(evt.checked()),
            }
            "Show a power's stats beside the pointer"
        }
    }
}

/// Whether the desktop grid's top-row dashboards and Info follow the page as it scrolls
/// ([`crate::pin_readouts_store`]).
#[component]
fn PinReadoutsToggle() -> Element {
    let mut pinned = use_context::<crate::pin_readouts_store::PinReadouts>().0;
    rsx! {
        label {
            class: "options-check",
            title: "Off, every panel scrolls with the page",
            input {
                r#type: "checkbox",
                checked: pinned(),
                onchange: move |evt| pinned.set(evt.checked()),
            }
            "Keep top-row dashboards and Info on screen while scrolling"
        }
    }
}

/// The crash reporter's off switch, and the sentence that says what it sends.
///
/// Reporting used to run whenever a DSN was compiled in, with nothing telling anyone and no way
/// to stop it. The notice matters as much as the switch, so [`crate::crash::REPORTING_NOTICE`]
/// lives beside the rule it describes rather than being written out here — a sentence kept
/// somewhere else goes on saying what used to be true.
///
/// Reads [`crate::crash::reporting_enabled`] once per render rather than holding a signal: the
/// authority is an `AtomicBool` the panic hook can read without awaiting, and a second copy is a
/// second thing to keep in step.
#[component]
fn CrashReportingToggle() -> Element {
    let mut on = use_signal(crate::crash::reporting_enabled);
    rsx! {
        label { class: "options-check",
            input {
                r#type: "checkbox",
                checked: on(),
                onchange: move |evt| {
                    crate::crash::set_reporting(evt.checked());
                    on.set(evt.checked());
                },
            }
            "Send crash reports"
        }
        p { class: "options-note", "{crate::crash::REPORTING_NOTICE}" }
    }
}

/// Pure app chrome — nothing in the calc reads this. Steps [`crate::ui_scale::MIN_PCT`]..=
/// [`crate::ui_scale::MAX_PCT`] by [`crate::ui_scale::STEP_PCT`]; the `.stepper`/`.step`
/// classes are the same shared chrome the header's build-level control and the Combat panel's
/// steppers already use.
#[component]
fn UiScaleControl() -> Element {
    let ui_scale = use_context::<crate::shell::UiScale>();
    let mut pct = ui_scale.pct;
    let current = pct();
    rsx! {
        div { class: "stepper",
            button {
                class: "step",
                r#type: "button",
                "aria-label": "Shrink the app",
                disabled: current <= crate::ui_scale::MIN_PCT,
                onclick: move |_| pct.set(current.saturating_sub(crate::ui_scale::STEP_PCT).max(crate::ui_scale::MIN_PCT)),
                "−"
            }
            span { class: "ui-scale__value mono", "{current}%" }
            button {
                class: "step",
                r#type: "button",
                "aria-label": "Grow the app",
                disabled: current >= crate::ui_scale::MAX_PCT,
                onclick: move |_| pct.set((current + crate::ui_scale::STEP_PCT).min(crate::ui_scale::MAX_PCT)),
                "+"
            }
        }
    }
}
