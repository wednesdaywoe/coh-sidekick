//! The Costume Browser: search Homecoming's costume parts and see them drawn, read from the
//! player's own install by the browser. Web only, a page of its own at [`PATH`] like Pigg
//! Wrangler, whose folder reading it borrows. This file holds what both builds compile: the
//! address, and the rule for finding Homecoming's two layers of game files.

#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(target_arch = "wasm32")]
pub use page::Page;

/// The page's address. The host answers any unknown path with `index.html` (wrangler.toml).
pub const PATH: &str = "/costume-browser";
pub const ENABLED: bool = false;

/// Whether the browser opened on this page. Read once, before the first render.
#[cfg(target_arch = "wasm32")]
pub fn is_current_page() -> bool {
    ENABLED
        && web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .is_some_and(|pathname| is_page_path(&pathname))
}

#[cfg(any(target_arch = "wasm32", test))]
fn is_page_path(pathname: &str) -> bool {
    pathname.trim_end_matches('/').eq_ignore_ascii_case(PATH)
}

/// Homecoming's two sets of archives, as indices into the found paths, each in path order.
/// `live` holds the current game and wins over `issue24`, the base game it was built on.
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Debug, PartialEq, Eq)]
struct Layers {
    live: Vec<usize>,
    base: Vec<usize>,
}

/// Finds `assets/live` and the `issue24` folder beside it among the found archive paths, or says
/// in words a player can act on why the folder they gave isn't a Homecoming install.
#[cfg(any(target_arch = "wasm32", test))]
fn find_layers(root: &str, paths: &[String]) -> Result<Layers, String> {
    let groups = crate::pigg_wrangler::group_by_folder(paths);
    let named = |want: &str| -> Vec<usize> {
        let ends = |folder: &str| {
            folder
                .rsplit('/')
                .next()
                .is_some_and(|last| last.eq_ignore_ascii_case(want))
        };
        (0..groups.len()).filter(|&g| ends(&groups[g].0)).collect()
    };
    let lives = named("live");
    let live = match lives.as_slice() {
        [one] => *one,
        [] => {
            let place = if root.is_empty() {
                "those files".to_string()
            } else {
                format!("“{root}”")
            };
            return Err(format!(
                "There is no Homecoming install in {place}: Homecoming keeps its game files in \
                 a folder called assets/live. Drag the Homecoming folder itself onto this page."
            ));
        }
        many => {
            let folders: Vec<&str> = many.iter().map(|&g| groups[g].0.as_str()).collect();
            return Err(format!(
                "That folder holds more than one Homecoming install ({}). Drag just one of them \
                 onto this page.",
                folders.join(", ")
            ));
        }
    };
    let live_folder = &groups[live].0;
    let parent = live_folder
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent);
    let base = named("issue24")
        .into_iter()
        .find(|&g| {
            let folder = &groups[g].0;
            folder.rsplit_once('/').map_or("", |(parent, _)| parent) == parent
        })
        .ok_or(
            "Homecoming's base game files (the assets/issue24 folder) were not found beside \
             assets/live. Drag the whole Homecoming folder onto this page, not just the live \
             folder inside it.",
        )?;
    Ok(Layers {
        live: groups[live].1.clone(),
        base: groups[base].1.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|path| path.to_string()).collect()
    }

    #[test]
    fn only_its_own_address_opens_the_page() {
        for path in ["/costume-browser", "/costume-browser/", "/Costume-Browser"] {
            assert!(is_page_path(path), "{path}");
        }
        for path in ["/", "/pigg-wrangler", "/costume-browser/x", "/costume"] {
            assert!(!is_page_path(path), "{path}");
        }
    }

    #[test]
    fn an_install_gives_live_and_the_issue24_beside_it() {
        let found = paths(&[
            "Homecoming/assets/live/bin.pigg",
            "Homecoming/assets/issue24/bin.pigg",
            "Homecoming/assets/beta/bin.pigg",
            "Homecoming/assets/issue24/a.pigg",
            "Homecoming/assets/live/a.pigg",
        ]);
        let layers = find_layers("Homecoming", &found).expect("a Homecoming install");
        assert_eq!(layers.live, [4, 0]);
        assert_eq!(layers.base, [3, 1]);
    }

    #[test]
    fn a_folder_that_is_not_a_whole_install_says_what_to_drag() {
        let rebirth = find_layers("Sweet Tea", &paths(&["Sweet Tea/piggs/bin.pigg"]));
        assert!(rebirth
            .unwrap_err()
            .contains("no Homecoming install in “Sweet Tea”"));
        let only_live = find_layers("live", &paths(&["live/bin.pigg"]));
        assert!(only_live.unwrap_err().contains("not just the live folder"));
        // An issue24 that is not live's sibling is someone else's.
        let stray = find_layers(
            "x",
            &paths(&["x/a/assets/live/bin.pigg", "x/b/assets/issue24/bin.pigg"]),
        );
        assert!(stray.unwrap_err().contains("not found beside"));
        let two = find_layers(
            "Games",
            &paths(&[
                "Games/A/assets/live/bin.pigg",
                "Games/B/assets/live/bin.pigg",
            ]),
        );
        assert!(two
            .unwrap_err()
            .contains("more than one Homecoming install"));
    }
}
