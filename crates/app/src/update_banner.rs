//! The "Sidekick has received an update" banner (the beta's `UpdateBanner`), for a tab or
//! desktop window older than what is published.
//!
//! **Web**: any change to code or data changes the one name the page loads,
//! and comparing the live page's name with the running one is the whole check.
//! No version file, no build step, nothing to forget on deploy.
//! Re-asks every few minutes.
//!
//! **Desktop**: the newest published release's tag, compared against the version compiled
//! into this binary — a newer tag is news, an equal one is the build the user already has.
//! Displays the releases page on startup, no refresh. The site's changelog date is NOT the
//! signal: it moves with every web push between desktop releases, and a banner that sends
//! the user to download the release they already run is a loop, not news.

use dioxus::prelude::*;

/// How often an open tab asks. A release is rare and the request is one small page.
#[cfg(target_arch = "wasm32")]
const CHECK_EVERY_MS: u32 = 5 * 60 * 1000;

/// The newest published release, prereleases included — the same surface the Download button
/// opens ([`crate::app_actions::DESKTOP_RELEASES_URL`]), so an RC counts as news here too.
/// `?per_page=1` because only the newest entry can outrank the running build.
#[cfg(not(target_arch = "wasm32"))]
const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/wednesdaywoe/coh-sidekick/releases?per_page=1";

/// How long a desktop build waits for that fetch before calling it not-news. Startup should
/// not visibly wait on a network at all; ten seconds is the far edge of patient.
#[cfg(not(target_arch = "wasm32"))]
const CHECK_TIMEOUT_SECS: u64 = 10;

/// Set just before the Refresh reload, so the new build opens What's new once.
const KEY_SHOW_WHATS_NEW: &str = "sk-show-whats-new";

/// The entry script's hashed name, read off a page's markup. Shared by both reads so the running
/// page and the live one are matched by the same pattern.
#[cfg(target_arch = "wasm32")]
const ENTRY_PATTERN: &str = r#"/assets\/([A-Za-z0-9_]+-dxh[0-9a-f]+\.js)/"#;

/// The build this tab is running, or `None` where the page names no hashed build.
#[cfg(target_arch = "wasm32")]
async fn running_build() -> Option<String> {
    let js = format!(
        "const s = document.querySelector('script[type=module][src*=\"/assets/\"]'); \
         const m = s && s.getAttribute('src').match({ENTRY_PATTERN}); \
         return m ? m[1] : null;"
    );
    document::eval(&js).await.ok()?.as_str().map(str::to_string)
}

/// Wait for the next check: the interval, or the moment the tab is looked at again, whichever
/// comes first. A tab brought back after a day should not show a stale build for five minutes.
#[cfg(target_arch = "wasm32")]
async fn wait_for_next_check() {
    let js = format!(
        "await new Promise(done => {{ \
           const wake = () => {{ if (document.visibilityState === 'visible') finish(); }}; \
           const finish = () => {{ clearTimeout(t); document.removeEventListener('visibilitychange', wake); done(); }}; \
           const t = setTimeout(finish, {CHECK_EVERY_MS}); \
           document.addEventListener('visibilitychange', wake); \
         }}); return true;"
    );
    let _ = document::eval(&js).await;
}

/// The build the server is serving now, or `None` when the page could not be fetched (offline,
/// a deploy mid-flight) — which is not news, so it shows nothing.
#[cfg(target_arch = "wasm32")]
async fn live_build() -> Option<String> {
    let js = format!(
        "try {{ \
           const r = await fetch('/', {{ cache: 'no-store' }}); \
           if (!r.ok) return null; \
           const m = (await r.text()).match({ENTRY_PATTERN}); \
           return m ? m[1] : null; \
         }} catch (_) {{ return null; }}"
    );
    document::eval(&js).await.ok()?.as_str().map(str::to_string)
}

/// Whether the last session's Refresh asked for What's new, clearing the request as it reads.
pub async fn take_whats_new_request() -> bool {
    let js = format!(
        "try {{ const v = localStorage.getItem({KEY_SHOW_WHATS_NEW:?}); \
           localStorage.removeItem({KEY_SHOW_WHATS_NEW:?}); return v === '1'; }} \
         catch (_) {{ return false; }}"
    );
    matches!(
        document::eval(&js).await.ok().and_then(|v| v.as_bool()),
        Some(true)
    )
}

/// A published release, read for its tag and nothing else — the desktop check never renders
/// the list, it only compares the tag against the version compiled into this binary.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(test, allow(dead_code))]
#[derive(serde::Deserialize)]
struct ReleaseTag {
    tag_name: String,
}

/// `v1.2.4` / `1.0.0-rc3` as `(1, 2, 4, None)` / `(1, 0, 0, Some("rc3"))`. Strict: three
/// numeric segments and nothing after them but a `-suffix`, so a tag that is not a version
/// can never out-rank the running build by accident.
fn parse_version(text: &str) -> Option<(u32, u32, u32, Option<&str>)> {
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let mut parts = core.split('.');
    let (major, minor, patch) = (
        parts.next()?.parse::<u32>().ok()?,
        parts.next()?.parse::<u32>().ok()?,
        parts.next()?.parse::<u32>().ok()?,
    );
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// Is the newest published release newer than the version compiled into this binary? Equal
/// is silence — the user already runs the newest release, which is the whole point: a
/// changelog pushed between desktop releases is not a download. A plain version outranks any
/// prerelease of the same core, and two prereleases rank by their suffix (`rc2` under
/// `rc3`). Junk on either side is silence, not news.
fn release_is_newer(latest: &str, running: &str) -> bool {
    let (Some((lmaj, lmin, lpat, lpre)), Some((rmaj, rmin, rpat, rpre))) =
        (parse_version(latest), parse_version(running))
    else {
        return false;
    };
    match (lmaj, lmin, lpat).cmp(&(rmaj, rmin, rpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (lpre, rpre) {
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (Some(l), Some(r)) => l > r,
            (None, None) => false,
        },
    }
}

/// The tag of the newest published release, or `None` on every failure: offline, a rate
/// limit, a non-200, and a body that is not the release list. All of them mean "no news",
/// not "broken" — the app never badgers a user it cannot check.
///
/// `dead_code` is allowed for test binaries: the fetch is a component edge — it fires once,
/// from the startup `use_future`, and no test runs a native component — while the unit tests
/// grade the pure comparison it feeds. The desktop QA check walks the wired path.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(test, allow(dead_code))]
async fn live_release_tag() -> Option<String> {
    let body = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(CHECK_TIMEOUT_SECS))
        .user_agent("coh-sidekick-update-check")
        .build()
        .ok()?
        .get(LATEST_RELEASE_URL)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    serde_json::from_str::<Vec<ReleaseTag>>(&body)
        .ok()?
        .first()
        .map(|release| release.tag_name.clone())
}

#[component]
pub fn UpdateBanner() -> Element {
    // The newer build found, held so a dismissal can name what it dismissed: a second release
    // after a dismissed one is news again.
    let mut found = use_signal(|| Option::<String>::None);
    let mut dismissed = use_signal(|| Option::<String>::None);

    use_future(move || async move {
        #[cfg(target_arch = "wasm32")]
        {
            let Some(running) = running_build().await else {
                return;
            };
            loop {
                wait_for_next_check().await;
                if let Some(live) = live_build().await {
                    if live != running {
                        found.set(Some(live));
                    }
                }
            }
        }
        // Desktop asks once per app start — the owner's decision, in the module header —
        // and the ask is the newest published release's tag against the version compiled
        // in: there is no live page to reload into, only a release to go and download.
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(tag) = live_release_tag().await {
                if release_is_newer(&tag, crate::app_info::APP_VERSION) {
                    found.set(Some(tag));
                }
            }
        }
    });

    let Some(build) = found() else {
        return rsx! {};
    };
    if dismissed().as_deref() == Some(build.as_str()) {
        return rsx! {};
    }
    // One banner, two closes: a tab reloads into the new build, a desktop binary cannot
    // replace its own installer's work, so it hands the user to the releases page through
    // the same door the sign-in and the About links use.
    #[cfg(target_arch = "wasm32")]
    let action = rsx! {
        button {
            class: "update-banner__refresh",
            r#type: "button",
            onclick: move |_| {
                document::eval(&format!(
                    "try {{ localStorage.setItem({KEY_SHOW_WHATS_NEW:?}, '1'); }} catch (_) {{}} \
                     location.reload();"
                ));
            },
            "Refresh"
        }
        span { "to load it. What's new will open once it has." }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let action = rsx! {
        button {
            class: "update-banner__refresh",
            r#type: "button",
            onclick: move |_| {
                crate::app_actions::open_external(crate::app_actions::DESKTOP_RELEASES_URL);
            },
            "Download"
        }
        span { "the new desktop build — your saved builds and layouts open unchanged." }
    };
    rsx! {
        div { class: "update-banner", role: "status",
            span { "Sidekick has received an update! Please" }
            {action}
            button {
                class: "update-banner__dismiss",
                r#type: "button",
                "aria-label": "Dismiss",
                title: "Hide until the next update",
                onclick: move |_| dismissed.set(Some(build.clone())),
                "×"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The comparison the whole desktop check turns on, graded on the shapes the two reads
    /// actually produce — tags off the releases list, the version out of this binary.
    #[test]
    fn a_newer_release_is_news_and_anything_else_is_silence() {
        assert!(release_is_newer("v1.2.5", "1.2.4"));
        assert!(release_is_newer("v1.3.0", "1.2.4"));
        assert!(release_is_newer("v2.0.0", "1.9.9"));
        assert!(
            !release_is_newer("v1.2.4", "1.2.4"),
            "the release the user already runs is not news — the loop this check exists to end"
        );
        assert!(
            !release_is_newer("v1.2.3", "1.2.4"),
            "a build ahead of the newest release (dev) says nothing"
        );
        // An RC is downloadable, and the Download button's page shows it: it is news.
        assert!(release_is_newer("v1.2.5-rc1", "1.2.4"));
        assert!(!release_is_newer("v1.2.5-rc1", "1.2.5-rc1"));
        assert!(
            release_is_newer("v1.2.5", "1.2.5-rc1"),
            "the plain version outranks its own RC"
        );
        assert!(release_is_newer("v1.2.5-rc2", "1.2.5-rc1"));
        for junk in [
            "<!DOCTYPE html>",
            "",
            "v1.2",
            "v1.2.4.1",
            "not-a-version",
        ] {
            assert!(
                !release_is_newer(junk, "1.2.4"),
                "{junk:?} must be silence"
            );
            assert!(
                !release_is_newer("v1.2.5", junk),
                "own version {junk:?} must be silence"
            );
        }
    }

    /// The version compiled into this very binary must parse as one the check can read —
    /// if `APP_VERSION` ever drifts into a shape `parse_version` refuses (a missed bump,
    /// a stray suffix), the desktop banner silently dies, and this is the only place that
    /// death is visible.
    #[test]
    fn the_built_in_version_stamps_the_build() {
        let version = crate::app_info::APP_VERSION;
        assert!(
            parse_version(version).is_some(),
            "the app's own version {version:?} must parse as a version"
        );
    }
}
