//! The shared-builds service — RB4d, the anon-reachable half of the cloud surface.
//!
//! Four calls, ported from the beta's `CoH-Sidekick/src/services/sharedBuilds.ts`:
//!
//! * [`search`] — the browse query, PostgREST against the `shared_builds_with_author` view with
//!   `visibility = 'public'`. This one *is* a table read, and that is not a contradiction of the
//!   row's ban on PostgREST shortcuts: the RLS policy grants anon SELECT on exactly the public
//!   rows, so a search over that grant can never enumerate an unlisted build. The single-row
//!   read is the one with no anon policy, and that is why it goes through the function.
//! * [`get_shared_build`] — `get-build`, the edge function that is the ONLY path a non-owner
//!   reads an unlisted build through. `get-build/index.ts:6-8` states why it exists: a looser
//!   anon read policy on `shared_builds` would let anyone holding the public anon key bulk-list
//!   every row. The function accepts one id and nothing else, so it cannot enumerate; the
//!   client mirrors that by never asking it anything but one exact id. There is no PostgREST
//!   shortcut here, on purpose.
//! * [`increment_views`] — the `increment_views` RPC. The function is `SECURITY DEFINER`, which
//!   is how an anon visitor may bump a public row's counter. Deliberately fire-and-forget at
//!   the call sites: the beta discards the promise (`sharedBuilds.ts:541`), and a failed view
//!   count is not worth a modal.
//! * [`submit_preview_backfill`] — `backfill-preview`, the anonymous-write half of the preview
//!   story: any visitor's browser may fill in a missing or stale social image, bounded server-
//!   side by a version gate and a shape check. Returns whether the server accepted the image,
//!   and mirrors the beta's never-throws contract at the call site (the caller reports the
//!   outcome to its parent either way). The *capture* half — rendering the 1200×880 card the
//!   server's shape check demands — is not built here; see the RB4d closure note.
//!
//! Every call below takes `&Cloud` rather than reaching for the manager itself, and every
//! call site in the UI goes through `account.prepared().await?` — RB4c's note says why it is
//! not `manager.client()`: the refresh has to be serialised under the lock, and the request is
//! then free to run. A service function that asked for a client directly would be a second
//! door around the one rule the session owns.
//!
//! The four above are RB4d's anon half and the file has since outgrown them: RB4e added the
//! owner acts ([`share_build`], [`update_build_visibility`], [`delete_build`], [`claim_builds`]),
//! and RB4k added [`my_builds`] — the vault read, the one call here scoped to an account rather
//! than to a build or to the public rows.

use super::{Cloud, CloudError};
use coh_data::DatasetId;
use serde::{Deserialize, Serialize};

/// The template [`crate::preview_card`] draws, sent with every picture it uploads as
/// `preview_template_version`. The server stores what it is told, up to its own
/// `CURRENT_PREVIEW_TEMPLATE_VERSION` (`supabase/functions/_shared/preview-image.ts`), so bump
/// that one first, deploy, then this. 6 was stamped by the server on
/// whatever a client drew, which is how 1.0's plain stand-in card passed for the beta's.
pub const CURRENT_PREVIEW_TEMPLATE_VERSION: u32 = 7;

/// Default page size for [`search`], matching the beta's `DEFAULT_PAGE_SIZE`.
pub const DEFAULT_PAGE_SIZE: usize = 20;

/// The visibility of a shared build row. `'private'`: owner only. `'unlisted'`: readable by
/// anyone with the exact share link, never surfaced in search. `'public'`: readable by link
/// AND listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildVisibility {
    Public,
    Unlisted,
    Private,
}

/// The columns a LIST read asks the view for — the whole of what a card draws, named one by
/// one rather than taken as `*`.
///
/// **`*` is what F19 was.** The view is `SELECT b.*, …`, so every list read pulled `build_json`
/// — the entire build document — for every row on the page, to draw a card that reads none of
/// it. Measured against the deployed project on 2026-09-18: a default page of twenty public
/// rows is 381,633 bytes under `*` and 13,377 under this list, so 96% of what a browse
/// downloaded was a document nothing on that screen could show. The cost is not only
/// bandwidth. One hostile row's document is decoded by every visitor's client on a page they
/// did not choose it from, which is the amplifier that made a Medium of a column nobody reads:
/// newest-first puts a fresh row at position one, and a document that fails to decode fails
/// the page rather than the row.
///
/// **`owner_token_hash` is the other reason to name columns.** `b.*` carries it, so the wide
/// read handed every visitor the sha256 of the ownership credential for every public row —
/// 1,575 of the 2,665 public rows carry one. It is not invertible (the token is a
/// `crypto.randomUUID`), which is what keeps it small, but nothing in this client has ever had
/// a use for the column and a projection that names its columns cannot carry it by accident.
/// **This does not close that exposure and must not be read as closing it**: the grant is the
/// server's, so anyone may still ask the view for the column directly, and `get-build` returns
/// it by id. That is F73, and it is fixed where it is granted, not here.
///
/// Spelled as one flat string because that is what PostgREST's `select` takes; the guard that
/// keeps it honest is in the tests, and it reads this constant rather than a copy of it.
pub const LIST_COLUMNS: &str = "id,name,description,archetype,archetype_name,primary_set,\
primary_name,secondary_set,secondary_name,level,author_name,server,tags,created_at,updated_at,\
views,user_id,visibility,preview_image_path,preview_template_version,portrait_url,\
author_handle,author_display_name,author_avatar_url";

/// A row of the `shared_builds_with_author` view as a LIST read returns it — one shared build
/// with its author's profile columns joined in, and without the build document itself. The
/// rebuild's domain model of a shared build is this wire shape, not a projection of it: the
/// fields the UI does not draw yet (author handle, avatar) belong to RB4f and are carried now
/// rather than dropped on the way through, which is the same instinct the parser mandate
/// applies one layer out.
///
/// **This is the type the three list surfaces hold** — the browse grid, the vault and the
/// favourites list — and it is a type that structurally cannot carry a build document, which
/// is a stronger statement than a query that happens not to ask for one. The document arrives
/// only through [`get_shared_build`], one build at a time, on the screen that loads it; there
/// it comes back as a [`SharedBuild`], which is this row plus that document.
///
/// **It deliberately does NOT `deny_unknown_fields`, and the reason is not the one it looks
/// like.** Denying them is the stricter shape and the first thing tried here: it turns a read
/// that went back to `select=*` into a loud refusal, which is the Rule 1 reading. The
/// suspicion was that it would break the detail view, because this type is also the flattened
/// half of [`SharedBuild`] and `get-build` answers `select('*')` under the service role —
/// twenty-five keys to an anonymous caller on 2026-09-18, `owner_token_hash` among them and
/// non-null. **That suspicion is wrong, and the mutation is what said so**: with the denial in
/// place a detail row carrying those extras still decodes, because serde documents
/// `deny_unknown_fields` as unsupported in combination with `flatten` and what it does there
/// is ignore it.
///
/// Which is the actual objection. The strict shape would buy a refusal on the list read while
/// the detail read kept whatever `flatten` happens to do this release, and a property that
/// holds by accident is one a patch version can take away — silently, on the path that reads a
/// stranger's document. So the type tolerates columns it did not ask for, that tolerance is
/// asserted rather than assumed
/// ([`the_list_type_ignores_columns_it_did_not_ask_for`]), and the projection is guarded where
/// it is actually spelled: the tests on [`LIST_COLUMNS`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedBuildSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub archetype: String,
    pub archetype_name: String,
    pub primary_set: String,
    pub primary_name: String,
    pub secondary_set: String,
    pub secondary_name: String,
    pub level: u32,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub views: u64,
    /// The owner's account id; `None` for an anonymous share (the beta's `user_id ?? null`).
    #[serde(default)]
    pub user_id: Option<String>,
    pub visibility: BuildVisibility,
    /// Object path in the `build-previews` bucket, or `None` if never rendered.
    #[serde(default)]
    pub preview_image_path: Option<String>,
    /// The template version the stored image was rendered under; a value older than
    /// [`CURRENT_PREVIEW_TEMPLATE_VERSION`] means the image is stale, not missing.
    #[serde(default)]
    pub preview_template_version: Option<u32>,
    /// A Homecoming Vault portrait address, or `None` (plan build-portraits).
    #[serde(default)]
    pub portrait_url: Option<String>,
    #[serde(default)]
    pub author_handle: Option<String>,
    #[serde(default)]
    pub author_display_name: Option<String>,
    #[serde(default)]
    pub author_avatar_url: Option<String>,
}

/// One shared build WITH its document — the shape [`get_shared_build`] answers with, and the
/// only shape in this module that carries a build.
///
/// A detail row is a list row plus the payload, and it is spelled that way rather than as a
/// second field list so the two cannot drift: add a column to the card and both reads get it,
/// because there is only one place to add it. `flatten` is what makes the wire agree — the
/// edge function answers with one flat object, and the split is this client's, not the
/// server's.
///
/// **The separation is the point of F19's fix.** A build document is a document from a
/// stranger: unbounded in size, unbounded in nesting until a parser refuses it, and refusing
/// it fails whatever read carried it. Confining it to this type confines that to the one
/// screen that asked for one build by id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedBuild {
    #[serde(flatten)]
    pub summary: SharedBuildSummary,
    /// The beta's `BuildExport` envelope — the whole build, as JSON. Kept whole rather than
    /// projected: "Load into Planner" hands it to the import reader verbatim.
    pub build_json: serde_json::Value,
}

/// What search is being asked to filter and sort by. Mirrors the beta's `SearchFilters`
/// (`types/shared.ts`), minus the fields nothing anon can act on yet.
///
/// `Serialize`/`Deserialize` exist for [`crate::browser_store`], which keeps the browser's
/// last search across close/reopen and reloads. The `#[serde(default)]` facets are that save's
/// forward-compatibility: a stored state missing one facet reads it as "unfiltered", the same
/// answer a fresh `Default` gives, rather than failing the whole state over one absent field.
/// The two page fields default to the app's own page one and page size, which are the only
/// values the browser ever writes — a missing `page` is page one, never zero, so the
/// validation in [`crate::browser_store::validate`] sees what the save meant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFilters {
    #[serde(default)]
    pub archetype: Option<String>,
    #[serde(default)]
    pub primary_set: Option<String>,
    #[serde(default)]
    pub secondary_set: Option<String>,
    /// Free-text query over name/description/author. Empty means no text filter.
    #[serde(default)]
    pub query: String,
    /// The canonical author filter (a specific account). `author_name` only filters when this
    /// is absent — for anonymous build cards there is no id to match.
    #[serde(default)]
    pub author_id: Option<String>,
    /// Display filter when no `author_id` is available.
    #[serde(default)]
    pub author_name: Option<String>,
    /// Tags a row must carry ALL of. Empty means no tag filter. Conjunctive because that is what
    /// the picker's chips read as — ticking `AFK farming` and `Budget` asks for builds that are
    /// both, not for the union, which would be a longer list than no filter at all on one of them.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sort_by: SortBy,
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}

impl Default for SearchFilters {
    fn default() -> Self {
        Self {
            archetype: None,
            primary_set: None,
            secondary_set: None,
            query: String::new(),
            author_id: None,
            author_name: None,
            tags: Vec::new(),
            sort_by: SortBy::Newest,
            page: 1,
            page_size: DEFAULT_PAGE_SIZE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortBy {
    Newest,
    Views,
}

impl Default for SortBy {
    /// The browse default: newest first. A persisted state that lost its sort reads back the
    /// default rather than "no sort", which the wire does not have.
    fn default() -> Self {
        Self::Newest
    }
}

/// A page of search results, with what the page control needs to know it is not alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResult {
    pub builds: Vec<SharedBuildSummary>,
    pub total: u64,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
}

/// The `tags=cs.{…}` value for an array-containment filter.
///
/// Every member is double-quoted and escaped. What that buys, measured against the deployed
/// project on 2026-09-17 rather than reasoned about:
///
///   * **A comma separates members, so a tag containing one would split.** This is the live
///     reason to quote. The curated thirty contain no comma, but the save dialog keeps a
///     FREE-TEXT field beside the chips, so a user-typed `solo, no incarnates` reaches here.
///   * **Leading and trailing whitespace is trimmed on an unquoted member** and kept on a quoted
///     one — `cs.{ High End}` matched 2 rows, `cs.{" High End"}` matched 0.
///   * **A quote or backslash would end the member list early**, which is why both are escaped.
///
/// **What it does NOT buy: surviving an interior space.** This comment used to say PostgREST
/// splits an unquoted brace list on whitespace, so `cs.{Perma Hasten}` asked for `Perma` and
/// `Hasten` and matched nothing. That is false, and it was disproved on the wire: `cs.{High End}`
/// and `cs.{"High End"}` returned the SAME two rows, while `cs.{High}` and `cs.{End}` each
/// returned none — so no split occurred. A Postgres array literal separates on commas only.
///
/// The correction is recorded because the claim was load-bearing in the wrong direction: it made
/// quoting look mandatory for the curated vocabulary, when it is actually mandatory for the
/// free-text field nobody cited.
fn tag_containment(tags: &[String]) -> String {
    let members: Vec<String> = tags
        .iter()
        .map(|tag| format!("\"{}\"", tag.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("cs.{{{}}}", members.join(","))
}

/// Build the PostgREST wire for a [`SearchFilters`]: the `eq.` filters, the websearch text
/// query, the order spec and the item slice. Kept apart from the call so the mapping is
/// gradeable without a runtime or a server — the filters are the whole of what search means,
/// and the transport's job is only to send them.
fn search_wire(
    filters: &SearchFilters,
) -> (Vec<(String, String)>, Option<&'static str>, (usize, usize)) {
    let mut params: Vec<(String, String)> = Vec::new();
    params.push(("visibility".to_string(), "eq.public".to_string()));
    if let Some(archetype) = filters.archetype.as_deref() {
        params.push(("archetype".to_string(), format!("eq.{archetype}")));
    }
    if let Some(primary) = filters.primary_set.as_deref() {
        params.push(("primary_set".to_string(), format!("eq.{primary}")));
    }
    if let Some(secondary) = filters.secondary_set.as_deref() {
        params.push(("secondary_set".to_string(), format!("eq.{secondary}")));
    }
    if let Some(author) = filters.author_id.as_deref() {
        params.push(("user_id".to_string(), format!("eq.{author}")));
    } else if let Some(author) = filters.author_name.as_deref() {
        params.push(("author_name".to_string(), format!("eq.{author}")));
    }
    if !filters.tags.is_empty() {
        params.push(("tags".to_string(), tag_containment(&filters.tags)));
    }
    let query = filters.query.trim();
    if !query.is_empty() {
        // `textSearch('name', q, { type: 'websearch' })` — postgrest-js encodes websearch as
        // `wfts`, and the terms are the query verbatim (URL-encoded by the transport).
        params.push(("name".to_string(), format!("wfts.{query}")));
    }
    let order = match filters.sort_by {
        SortBy::Newest => Some("created_at.desc,id.asc"),
        SortBy::Views => Some("views.desc,id.asc"),
    };
    let from = (filters.page.saturating_sub(1)) * filters.page_size;
    let range = (from, from + filters.page_size.saturating_sub(1));
    (params, order, range)
}

/// The view every list read reads, named once — the same one [`super::favorites`] reads its
/// starred rows back out of, because a favourite is a shared build and there is one shape for
/// that.
pub(super) const BUILDS_VIEW: &str = "shared_builds_with_author";

/// One page of list rows, with the total. **The one place a paged list read names its
/// columns.**
///
/// Split from [`search`] for the reason [`search_wire`] is split from it — but this half is the
/// projection rather than the filter, and after F19 that is the half worth confining. A
/// projection spelled at each call site only has to be widened at one of them to be wide
/// everywhere; spelled here, `select=*` is a one-word mutation in a line the tests below read.
async fn list_page(
    cloud: &Cloud,
    filters: &[(&str, &str)],
    order: Option<&str>,
    range: Option<(usize, usize)>,
) -> Result<(Vec<SharedBuildSummary>, u64), CloudError> {
    cloud
        .select_counted::<SharedBuildSummary>(BUILDS_VIEW, LIST_COLUMNS, filters, order, range)
        .await
}

/// The state a [`list_rows`] walk carries between pages: what it has collected, which ids it
/// has seen, and how far it has scanned. Pure apart from the pages handed to it, so the stop
/// rule is gradeable without a server — the truncation this exists to prevent WAS a stop rule.
#[derive(Default)]
struct Walk {
    rows: Vec<SharedBuildSummary>,
    seen: std::collections::HashSet<String>,
    scanned: usize,
}

/// What [`Walk::absorb`] decided after one page arrived.
#[derive(Debug)]
enum WalkNext {
    /// The scan reached the server's own total: the list is complete.
    Done,
    /// Rows are still counted ahead; resume at the carried offset.
    More,
    /// The server counted rows ahead and handed none back. Ending here would ship a short
    /// list wearing a complete list's clothes, so the refusal travels instead.
    Refused(String),
}

impl Walk {
    /// Fold one arrived page in and answer what the next step is. Dedupes AS rows arrive: an
    /// offset walk under a concurrent write re-hands the row the gap shifted onto the boundary,
    /// and a repeated id is a repeated Dioxus key. Advances by the rows ACTUALLY delivered, not
    /// by the rows asked for, so a deployment capping below the ask still drains.
    fn absorb(&mut self, batch: Vec<SharedBuildSummary>, server_total: u64) -> WalkNext {
        let arrived = batch.len();
        self.scanned += arrived;
        for row in batch {
            if self.seen.insert(row.id.clone()) {
                self.rows.push(row);
            }
        }
        if self.scanned as u64 >= server_total {
            return WalkNext::Done;
        }
        if arrived == 0 {
            return WalkNext::Refused(format!(
                "the list read stopped at {} of {server_total} rows: an empty page arrived with rows still counted ahead",
                self.scanned
            ));
        }
        WalkNext::More
    }
}

/// Every list row matching a filter — the vault ([`my_builds`]) and the favourites list
/// ([`super::favorites::favorite_builds`]). The other half of [`list_page`], and the other
/// place the projection is named.
///
/// **One request is not "every row".** The server answers any single request with at most its
/// `db-max-rows` rows (1000 on the deployed project), so an unpaged read arrives silently
/// truncated for any account past that many builds — the vault once showed "0 of 1000" to an
/// account whose dark-dark builds all sat past the cut. [`Walk`] holds the stop rule; the loop
/// here only transports pages and turns its verdict into a result.
pub(super) async fn list_rows(
    cloud: &Cloud,
    filters: &[(&str, &str)],
    order: Option<&str>,
) -> Result<Vec<SharedBuildSummary>, CloudError> {
    /// Rows asked for per step. A server capping lower simply answers with less, and the walk
    /// keeps going off the total.
    const WALK_PAGE_ROWS: usize = 1000;
    /// Hard stop on a walk that cannot finish — a server answering full pages while always
    /// reporting more rows ahead would otherwise spin the vault's loading state forever.
    const WALK_MAX_PAGES: usize = 100;

    let mut walk = Walk::default();
    for _ in 0..WALK_MAX_PAGES {
        let from = walk.scanned;
        let (batch, server_total) = cloud
            .select_counted::<SharedBuildSummary>(
                BUILDS_VIEW,
                LIST_COLUMNS,
                filters,
                order,
                Some((from, from.saturating_add(WALK_PAGE_ROWS - 1))),
            )
            .await?;
        match walk.absorb(batch, server_total) {
            WalkNext::Done => return Ok(walk.rows),
            WalkNext::More => {}
            WalkNext::Refused(reason) => {
                return Err(CloudError::Decode {
                    detail: reason,
                    body: String::new(),
                })
            }
        }
    }
    Err(CloudError::Decode {
        detail: format!("the list read did not finish in {WALK_MAX_PAGES} pages"),
        body: String::new(),
    })
}

/// Search public shared builds, paginated. `filters.page` is 1-based, like the beta's.
pub async fn search(cloud: &Cloud, filters: &SearchFilters) -> Result<SearchResult, CloudError> {
    let (params, order, range) = search_wire(filters);
    let refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let (builds, total) = list_page(cloud, &refs, order, Some(range)).await?;
    let total_pages = if total == 0 {
        0
    } else {
        total.div_ceil(filters.page_size as u64) as usize
    };
    Ok(SearchResult {
        builds,
        total,
        page: filters.page,
        page_size: filters.page_size,
        total_pages,
    })
}

/// The order the vault read (the "My builds" tab) comes back in.
///
/// The default is the order the beta's `getMyBuilds` ships (`sharedBuilds.ts:698`): the build
/// touched last first, because the list is a workspace and the one wanted first is the one
/// last touched — the opposite of what the public browse defaults to, which sorts by
/// publication. The rest are the orders the request asked for — by publication, and by name —
/// and each is one PostgREST order spec the SERVER applies, so the client draws the rows in
/// the order it was given them and never re-sorts a list it was told the order of.
///
/// The name orders carry an `updated_at.desc` tiebreak: two rows may share a name (quick shares
/// file under the same generated name — see [`quick_share_name`]), and without a tiebreak
/// their relative order is whatever the planner says, which is a different order on every
/// refetch. Every order carries `id.asc` as its LAST key for the same reason one size down:
/// the vault read walks pages ([`list_rows`]), and an offset walk over tied keys can skip or
/// repeat the rows straddling a boundary between two requests — a total order is what makes
/// the pages tile instead of overlap.
///
/// `Serialize`/`Deserialize` are here for [`crate::browser_store`], which saves the chosen order
/// beside the vault's filter: the order is an option the user picks as much as a facet is, and a
/// save that remembered "Tanker" but forgot "Name (A–Z)" would be the same reset in a smaller
/// hat. The wire spelling is the enum's own name, so a rename is a save that no longer decodes —
/// which is the answer [`crate::browser_store`] gives every unknown value, rather than a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VaultSort {
    /// Last edited first — the beta's `getMyBuilds` order, and the default.
    RecentlyEdited,
    /// Newest by creation first.
    Newest,
    /// Oldest by creation first.
    Oldest,
    /// Name, A to Z.
    NameAsc,
    /// Name, Z to A.
    NameDesc,
}

impl Default for VaultSort {
    /// The tab opens in the order it shipped in: the last edit first.
    fn default() -> Self {
        Self::RecentlyEdited
    }
}

impl VaultSort {
    /// The PostgREST `order` spec this sort reads with. `created_at` and `updated_at` are
    /// ISO-8601, which sort lexicographically the way they sort chronologically, and the spec
    /// is what the server applies — a multi-key spec is comma-joined the way the wire spells
    /// it. Every spec ends in `id.asc`: the vault read walks pages ([`list_rows`]), and offset
    /// pages over tied keys can skip or repeat the rows straddling a boundary between two
    /// requests, so the order has to be total. `id` is the primary key, which makes it so.
    pub fn order(self) -> &'static str {
        match self {
            Self::RecentlyEdited => "updated_at.desc,id.asc",
            Self::Newest => "created_at.desc,id.asc",
            Self::Oldest => "created_at.asc,id.asc",
            Self::NameAsc => "name.asc,updated_at.desc,id.asc",
            Self::NameDesc => "name.desc,updated_at.desc,id.asc",
        }
    }
}

/// The PostgREST wire for [`my_builds`]: one `eq.` on the owning account, in the order the
/// user asked for.
///
/// Split out for the reason [`search_wire`] is — the filter IS the meaning of "mine", and a
/// filter that silently widened would list somebody else's builds under the user's own tab.
/// Gradeable without a server.
fn my_builds_wire(user_id: &str, sort: VaultSort) -> (Vec<(String, String)>, &'static str) {
    (
        vec![("user_id".to_string(), format!("eq.{user_id}"))],
        sort.order(),
    )
}

/// Every build filed under an account — the vault list (RB4k), and the beta's `getMyBuilds`.
///
/// A PostgREST read rather than an edge function, and that is not the shortcut the module doc
/// bans. The ban is on reading rows an anon policy does not grant; this read is scoped by the
/// caller's OWN account id and runs under their session's bearer, so RLS answers it with exactly
/// the rows the server already agrees are theirs.
///
/// **No pager UI, but the read itself walks.** [`list_rows`] pages under the server's per-request
/// row cap, because "tens of rows" turned out to be an assumption and not a fact: an account past
/// the cap lost everything older than the first thousand, silently, and the beta's identical
/// unpaged read lost them the same way. What stays mirrored from the beta is the SHAPE — one list
/// call, no page controls around an empty state — not the single-request transport beneath it.
///
/// `sort` is the order the read comes back in ([`VaultSort`]); the default keeps the beta's
/// last-edit-first order, and a changed sort is one refetch, which is the cost of the order
/// being the server's rather than a re-sort of the rows the client already holds.
///
/// **The beta's pre-migration tolerance is deliberately NOT ported.** `getMyBuilds` sniffs the
/// error text for `user_id` and `does not exist` and answers with an empty list, covering a
/// deployment whose `user_id` column had not been added yet. Two reasons it does not come across:
///
///   * The state is gone. `GET /rest/v1/shared_builds_with_author?select=id,user_id,updated_at`
///     against the deployed project on 2026-09-17 returned rows with a populated `user_id`, and
///     the contrast — asking for a column that genuinely is absent — answered `42703 / HTTP 400`,
///     which is the shape the sniff was written for. The migration is applied.
///   * It is a Rule 1 violation on the worst possible surface. "You have no builds" is a
///     complete, plausible answer, and it would be a lie told about the user's own saved work
///     while the server was refusing the question. A visible error is a bug report; an empty
///     vault is a support ticket about lost builds.
///
/// So a failure here is `Err`, whatever it was.
pub async fn my_builds(
    cloud: &Cloud,
    user_id: &str,
    sort: VaultSort,
) -> Result<Vec<SharedBuildSummary>, CloudError> {
    let (filters, order) = my_builds_wire(user_id, sort);
    let refs: Vec<(&str, &str)> = filters
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    list_rows(cloud, &refs, Some(order)).await
}

/// The vault's own filter: the one the CLIENT applies, over rows it already holds.
///
/// [`SearchFilters`] is the browse query — every facet of it becomes a PostgREST parameter,
/// because the public list is thousands of rows and the server is the only thing that can
/// narrow it. The vault is the opposite shape: [`my_builds`] is unpaged and uncounted on
/// purpose (a personal vault is tens of rows), so every row is already in memory and a filter
/// over it costs nothing but a comparison. Sending this one to the server would be a request
/// per keystroke to narrow a list the client is holding.
///
/// **The facets are independent, and that is a choice.** The browse tab narrows its primary and
/// secondary pickers to the chosen archetype and clears them when the archetype changes,
/// because its options come from the dataset and a Tanker's list is not a Blaster's. Here the
/// options come from the rows themselves — the archetypes and sets this account actually has —
/// so every facet is a short list of things that exist, and combining two of them narrows
/// rather than contradicts. Nothing resets when another facet changes, which is one less rule
/// to explain and one less way to lose a filter the user set.
///
/// **The text is a conjunction of terms**, not one substring: "tank dark" finds a Tanker in
/// Dark Armor, where a single substring would find nothing. Each term is matched
/// case-insensitively against the name, the description, the archetype and both powersets, the
/// tags and the server — the fields a card draws, so a search can never match a row for a
/// reason the user cannot see on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultFilter {
    /// Free text, matched term by term. Empty means no text filter.
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub archetype: Option<String>,
    #[serde(default)]
    pub primary_set: Option<String>,
    #[serde(default)]
    pub secondary_set: Option<String>,
    /// The row's own visibility. A vault holds all three, and "which of these did I publish" is
    /// a question the bulk buttons beside it make worth asking.
    #[serde(default)]
    pub visibility: Option<BuildVisibility>,
}

impl VaultFilter {
    /// Whether this filter keeps every row — the state the count line reads as "60 builds"
    /// rather than "60 of 60".
    pub fn is_empty(&self) -> bool {
        self.query.trim().is_empty()
            && self.archetype.is_none()
            && self.primary_set.is_none()
            && self.secondary_set.is_none()
            && self.visibility.is_none()
    }

    /// Whether one row survives the filter. Every facet is conjunctive: a row must satisfy all
    /// of them, and a facet that is unset asks nothing.
    pub fn matches(&self, row: &SharedBuildSummary) -> bool {
        if let Some(archetype) = self.archetype.as_deref() {
            if row.archetype != archetype {
                return false;
            }
        }
        if let Some(primary) = self.primary_set.as_deref() {
            if row.primary_set != primary {
                return false;
            }
        }
        if let Some(secondary) = self.secondary_set.as_deref() {
            if row.secondary_set != secondary {
                return false;
            }
        }
        if let Some(visibility) = self.visibility {
            if row.visibility != visibility {
                return false;
            }
        }
        let terms: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        if terms.is_empty() {
            return true;
        }
        let haystack = [
            row.name.as_str(),
            row.description.as_str(),
            row.archetype_name.as_str(),
            row.primary_name.as_str(),
            row.secondary_name.as_str(),
            row.server.as_str(),
        ]
        .join(" ")
        .to_lowercase();
        let tags = row.tags.join(" ").to_lowercase();
        terms
            .iter()
            .all(|term| haystack.contains(term) || tags.contains(term))
    }
}

/// Read one shared build by exact id, through `get-build` — the only path a non-owner reads an
/// unlisted build through (see the module doc and `get-build/index.ts:6-8`).
///
/// `Ok(None)` means the server answered 404 — unknown id, or private and not the owner, which
/// the function deliberately answers the same way so a 403 can never confirm an id exists.
/// Every other failure (network, the gateway, a 500) is `Err`, because a soft "not found" would
/// burn the evidence that the read path itself is broken.
pub async fn get_shared_build(cloud: &Cloud, id: &str) -> Result<Option<SharedBuild>, CloudError> {
    let body = serde_json::json!({ "id": id });
    match cloud.invoke::<_, SharedBuild>("get-build", &body).await {
        Ok(build) => Ok(Some(build)),
        Err(error) => map_get_error(error),
    }
}

/// The one error mapping the service owns. A 404 is the function's normal answer for "unknown,
/// or private and not yours" — the function responds the same either way so a 403 can never
/// confirm an id exists — and reads as `Ok(None)`. Every other failure (network, the gateway, a
/// 500) is carried as `Err`, because a soft "not found" would burn the evidence that the read
/// path itself is broken.
fn map_get_error(error: CloudError) -> Result<Option<SharedBuild>, CloudError> {
    match error {
        CloudError::Refused { status: 404, .. } => Ok(None),
        other => Err(other),
    }
}

/// Bump a build's public view counter, fire-and-forget. `increment_views` is `SECURITY
/// DEFINER`, so an anonymous visitor may call it; the beta discards the result
/// (`sharedBuilds.ts:541`) and the call sites here do the same — a view count failing is
/// not worth a modal, and the row that opens a detail page owns the choice.
pub async fn increment_views(cloud: &Cloud, id: &str) -> Result<(), CloudError> {
    cloud
        .rpc_empty("increment_views", &serde_json::json!({ "build_id": id }))
        .await
}

/// The server's answer to a backfill write.
#[derive(Deserialize)]
struct BackfillResponse {
    #[serde(default)]
    success: bool,
}

/// Submit a preview image for `id`, mirroring the beta's `submitPreviewBackfill`
/// (`sharedBuilds.ts:563-571`): no auth of its own — any visitor's browser can be the one that
/// generates an image — and the server only accepts a write when the row's stored version is
/// missing or behind [`CURRENT_PREVIEW_TEMPLATE_VERSION`], then shape-checks the PNG
/// (exactly 1200×880, under the byte cap) before storing it.
///
/// Returns whether the server accepted the image. `skipped` (server answered "nothing to do")
/// counts as success, exactly as the beta reads `!error && !data?.error`. The error is carried
/// rather than collapsed into `Ok(false)` so a caller that does want to know why can; the
/// beta's never-throws UI contract is a property of whatever orchestrates the capture, not of
/// this function.
pub async fn submit_preview_backfill(
    cloud: &Cloud,
    id: &str,
    preview_image_base64: &str,
) -> Result<bool, CloudError> {
    let body = serde_json::json!({
        "id": id,
        "preview_image_base64": preview_image_base64,
        "preview_template_version": CURRENT_PREVIEW_TEMPLATE_VERSION,
    });
    let response = cloud
        .invoke::<_, BackfillResponse>("backfill-preview", &body)
        .await?;
    Ok(response.success)
}

/// Whether viewing this build should try to fill in / refresh its preview image — the beta's
/// `needsPreviewCapture` (`BuildDetailPage.tsx:36-42`): private builds never (their page is
/// not public, so there is no unfurl to serve); a build with no image always; a build whose
/// image predates the live template needs a re-render.
pub fn preview_needs_backfill(build: &SharedBuildSummary) -> bool {
    if build.visibility == BuildVisibility::Private {
        return false;
    }
    if build.preview_image_path.is_none() {
        return true;
    }
    build
        .preview_template_version
        .is_none_or(|version| version < CURRENT_PREVIEW_TEMPLATE_VERSION)
}

/// Whether this planner can render `build`'s own preview faithfully: only when the build names
/// the dataset this instance has actually loaded. The capture reads the build against the
/// loaded database, so asking it to draw a foreign-fork build would render the wrong data as
/// if it were the build — the exact soft-wrong-number failure Rule 1 exists to catch. A
/// foreign-fork build simply keeps no capture and stays in the missing-preview state, which is
/// the state that triggered the attempt.
/// Which fork a row names is [`coh_data::skif::probe_dataset`]'s question, not a second copy of
/// it here. The spelling depends on the version — v5 says `build.dataset`, the legacy tier says
/// `build.serverId` — and RB4d's first cut read only the legacy one. That was invisible while
/// every row in the table was beta-authored v4, and would have started silently refusing every
/// capture the moment RB4e began writing v5 rows: a build shared from this app, opened in this
/// app, declining to render its own preview for a reason nothing logged.
pub fn preview_capture_matches(build_json: &serde_json::Value, loaded: DatasetId) -> bool {
    let Ok(text) = serde_json::to_string(build_json) else {
        return false;
    };
    coh_data::skif::probe_dataset(&text) == Some(loaded)
}

// ============================================================
// RB4e — the owner-scoped half: save, share, delete.
// ============================================================

/// Hourly save/share limits, mirroring `share-build/index.ts`'s own constants.
///
/// **A hint, never a decision.** The server is authoritative and returns live counters on every
/// successful save; these exist only to warn *before* a call and to fill in a message when a 429
/// arrives in the older unstructured shape. Nothing here refuses a call — a client that enforced
/// its own copy of a server's limit would refuse saves the server would have accepted, and would
/// do it from a constant that drifts silently the day the function is redeployed.
///
/// The beta's third constant, `windowHours`, is not mirrored. It was, until RB4g deleted the
/// module-wide `allow(dead_code)` and it turned out nothing read it: both messages below say
/// "hour" in prose, so the copy was a mirror nobody looked in.
pub const SHARE_RATE_LIMIT: u32 = 10;
/// Saved (private library) builds per hour. `'private'` and `'unlisted'` share this bucket.
pub const VAULT_RATE_LIMIT: u32 = 50;

/// Which hourly bucket a save was metered against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateLimitAction {
    /// A public share.
    Share,
    /// A saved build — private, unlisted, or a visibility-preserving re-save.
    Vault,
}

impl RateLimitAction {
    /// The bucket the SERVER will meter a save against, from the visibility the client asked for.
    ///
    /// `share-build/index.ts:175` is the rule, verbatim: `meterAsPublic = visibilityProvided &&
    /// visibility === 'public'`. An omitted visibility is a visibility-preserving re-save and
    /// meters as a vault action.
    ///
    /// **This deliberately does not mirror the beta's client-side copy**, which reads
    /// `visibility === 'private' || 'unlisted' ? 'vault' : 'share'` (`sharedBuilds.ts:355-357`)
    /// and so answers `share` for the omitted case the server calls `vault`. That copy is only
    /// reachable when the server sends an unstructured 429, and its disagreement costs the user a
    /// message naming the wrong bucket and the wrong number — "you've hit the limit (10 public
    /// shares)" for a limit of 50 saved builds. Mirroring the function rather than the beta's
    /// mirror of it is the whole reason this is a function and not a literal.
    pub fn for_requested(visibility: Option<BuildVisibility>) -> Self {
        match visibility {
            Some(BuildVisibility::Public) => Self::Share,
            _ => Self::Vault,
        }
    }

    pub fn limit(self) -> u32 {
        match self {
            Self::Share => SHARE_RATE_LIMIT,
            Self::Vault => VAULT_RATE_LIMIT,
        }
    }

    /// What this bucket is called in a sentence addressed to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Share => "public shares",
            Self::Vault => "saved builds",
        }
    }
}

/// The live counters a successful save comes back with. The server's numbers, not ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct RateLimitInfo {
    pub action: RateLimitAction,
    pub limit: u32,
    pub remaining: u32,
}

/// A refused save, with enough to say when the limit lifts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateLimited {
    pub action: RateLimitAction,
    pub limit: u32,
    /// Seconds until the oldest in-window request ages out. `0` when the server did not say —
    /// the older unstructured 429 — and the message then says "within the hour" rather than
    /// inventing a countdown.
    pub retry_after_seconds: u64,
    pub reset_at: Option<String>,
}

/// The structured fields `share-build` puts beside the message on a 429. Every one optional,
/// because the older deployed shape is a bare `{"error": "..."}` at status 429 and this has to
/// read that too.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RefusalBody {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    action: Option<RateLimitAction>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    retry_after_seconds: Option<u64>,
    #[serde(default)]
    reset_at: Option<String>,
}

/// Why a save, visibility change, delete or claim did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareError {
    /// The hourly limit, with the countdown. Split from [`Self::Cloud`] because it is the one
    /// refusal that is not a fault and that the user can act on by waiting.
    RateLimited(RateLimited),
    /// An update was asked for with neither an owner token for that build nor a session — there
    /// is no credential to prove ownership with, so the call is not worth making.
    NotOwned,
    /// The action is account-only and there is no session.
    SignInRequired,
    Cloud(CloudError),
}

impl From<CloudError> for ShareError {
    fn from(error: CloudError) -> Self {
        Self::Cloud(error)
    }
}

impl std::fmt::Display for ShareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited(limit) => write!(f, "{}", rate_limit_message(limit)),
            Self::NotOwned => write!(
                f,
                "this browser holds no owner token for that build, and there is no session"
            ),
            Self::SignInRequired => write!(f, "sign in to do that"),
            Self::Cloud(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ShareError {}

/// The sentence a hit limit gets, mirroring the beta's `formatRateLimitMessage`: a precise
/// countdown when the server reported one, and "within the hour" when it did not — never a
/// fabricated number standing in for a fact the server withheld.
pub fn rate_limit_message(limit: &RateLimited) -> String {
    let head = format!(
        "You've hit the hourly limit ({} {}).",
        limit.limit,
        limit.action.label()
    );
    if limit.retry_after_seconds == 0 {
        return format!("{head} Please try again within the hour.");
    }
    let minutes = limit.retry_after_seconds.div_ceil(60).max(1);
    let plural = if minutes == 1 { "" } else { "s" };
    format!("{head} Try again in ~{minutes} min{plural}.")
}

/// The proactive one-liner shown before any limit is hit (the beta's `rateLimitHint`).
pub fn rate_limit_hint(action: RateLimitAction) -> String {
    format!("Up to {} {} per hour.", action.limit(), action.label())
}

/// Read a refusal, and decide whether it is the hourly limit.
///
/// Three tells, any of which is enough, mirroring `sharedBuilds.ts:344`: the 429 status, the
/// structured `code: "rate_limited"`, or the message saying so in words. Three rather than one
/// because the deployed function and the current source do not answer identically, and a client
/// that recognised only the newest shape would report a rate limit as an unexplained failure
/// against the older one.
///
/// `requested` is the visibility the call asked for, used only to name the bucket when the
/// server's answer did not — see [`RateLimitAction::for_requested`].
fn classify_refusal(error: CloudError, requested: Option<BuildVisibility>) -> ShareError {
    let CloudError::Refused {
        status,
        ref message,
        ref body,
    } = error
    else {
        return ShareError::Cloud(error);
    };
    let parsed: RefusalBody = serde_json::from_str(body).unwrap_or_default();
    let says_so = parsed.code.as_deref() == Some("rate_limited")
        || parsed
            .error
            .as_deref()
            .unwrap_or(message)
            .to_lowercase()
            .contains("rate limit");
    if status != 429 && !says_so {
        return ShareError::Cloud(error);
    }
    let action = parsed
        .action
        .unwrap_or_else(|| RateLimitAction::for_requested(requested));
    ShareError::RateLimited(RateLimited {
        action,
        limit: parsed.limit.unwrap_or_else(|| action.limit()),
        retry_after_seconds: parsed.retry_after_seconds.unwrap_or(0),
        reset_at: parsed.reset_at,
    })
}

/// Everything `share-build` is told about a build being saved.
///
/// The identity columns are carried explicitly rather than re-read out of `build_json`, which is
/// what the beta does (`sharedBuilds.ts:280-296`). Two reasons, and the second is the real one:
/// v5 spells the archetype as a bare id where v4 spelled it `{ id, name }`, so a re-read would
/// need version-aware code to find what the caller already has — and the display NAMES are the
/// database's, not the file's. A build file carries ids; "Illusion Control" is what the loaded
/// dataset calls that id today. Reading the name back out of the build would ship whatever name
/// was current when the build was authored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareInput {
    pub name: String,
    pub description: String,
    pub archetype: String,
    pub archetype_name: String,
    pub primary_set: String,
    pub primary_name: String,
    pub secondary_set: String,
    pub secondary_name: String,
    pub level: u8,
    pub author_name: String,
    pub server: String,
    pub tags: Vec<String>,
    /// The `{version, build}` envelope, as [`coh_data::skif::encode`] writes it.
    pub build_json: serde_json::Value,
    /// `None` means "do not send the field at all" — on an update that tells the server to
    /// PRESERVE the row's current visibility. It must not be defaulted to `Public` here: the
    /// omission is load-bearing, and defaulting it would silently re-publish a build the user
    /// had made private since sharing it (`sharedBuilds.ts:298-303`).
    pub visibility: Option<BuildVisibility>,
    /// Set to update an existing row rather than create one.
    pub existing_id: Option<String>,
    /// The social card, already rendered and base64'd. Best-effort: the field is simply absent
    /// when capture failed, and the server keeps whatever image the row already had rather than
    /// nulling it.
    pub preview_image_base64: Option<String>,
    /// What the save does to the build's portrait. `Keep` leaves the field out, which the server
    /// reads as "leave it": quick share and older paths must not wipe a portrait.
    pub portrait: PortraitChange,
}

/// A save's effect on the build's vault portrait (plan build-portraits).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PortraitChange {
    #[default]
    Keep,
    /// A vault portrait address, or `None` to remove it.
    Set(Option<String>),
}

/// What the server said about a save.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Shared {
    pub id: String,
    /// Minted by the server on a CREATE only, and the only copy of it that will ever exist —
    /// the row stores a SHA-256. [`super::owner_store`] is where it has to land.
    #[serde(default)]
    pub owner_token: Option<String>,
    #[serde(default)]
    pub updated: bool,
    /// `rateLimit` on the wire while `owner_token` beside it is snake_case — the function
    /// spells its own response both ways in one object (`share-build/index.ts:319` and `:349`),
    /// so this rename is mirroring the server rather than tidying it.
    #[serde(default, rename = "rateLimit")]
    pub rate_limit: Option<RateLimitInfo>,
}

/// The `share-build` request body.
///
/// Split from [`share_build`] so the omission rules are gradeable without a server: which fields
/// are present is the whole contract here, and two of them (`visibility`, `owner_token`) mean
/// something different by being absent than by being null.
fn share_payload(input: &ShareInput, owner_token: Option<&str>) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "name": input.name,
        "description": input.description,
        "archetype": input.archetype,
        "archetype_name": input.archetype_name,
        "primary_set": input.primary_set,
        "primary_name": input.primary_name,
        "secondary_set": input.secondary_set,
        "secondary_name": input.secondary_name,
        "level": input.level,
        "author_name": input.author_name,
        "server": input.server,
        "tags": input.tags,
        "build_json": input.build_json,
    });
    let map = payload.as_object_mut().expect("a json! object");
    // Only when explicitly set — see `ShareInput::visibility`.
    if let Some(visibility) = input.visibility {
        map.insert(
            "visibility".to_string(),
            serde_json::to_value(visibility).expect("a unit enum"),
        );
    }
    if let Some(id) = &input.existing_id {
        map.insert(
            "existing_id".to_string(),
            serde_json::Value::from(id.clone()),
        );
    }
    if let Some(token) = owner_token {
        map.insert("owner_token".to_string(), serde_json::Value::from(token));
    }
    // Absent rather than null when capture failed: `uploadPreviewImage` leaves the column
    // untouched on a non-string, so a stale-but-present image beats no image.
    if let Some(image) = &input.preview_image_base64 {
        map.insert(
            "preview_image_base64".to_string(),
            serde_json::Value::from(image.clone()),
        );
        map.insert(
            "preview_template_version".to_string(),
            serde_json::Value::from(CURRENT_PREVIEW_TEMPLATE_VERSION),
        );
    }
    if let PortraitChange::Set(url) = &input.portrait {
        map.insert("portrait_url".to_string(), serde_json::json!(url));
    }
    payload
}

/// Save a build to the shared repository — create, or update in place.
///
/// **On the session refresh the beta does here and this does not.** `shareBuild` calls
/// `supabase.auth.refreshSession()` unconditionally before the invoke, to dodge a 401 from an
/// expired JWT. That job is already done, once, upstream: every call site reaches this through
/// `account.prepared().await?`, which refreshes inside the lock when the token is within its
/// expiry margin (RB4b). Mirroring the unconditional refresh would not be belt-and-braces but a
/// second door around that rule — and an expensive one, because **a GoTrue refresh token is
/// single-use**: a forced refresh on every save spends a token the margin rule did not need to
/// spend, and `refresh_failure` reads a refusal as a dead session.
///
/// `signed_in` is whether there is a session. It decides only whether an update may be attempted
/// without an owner token, exactly as the beta's `!ownerToken && !user` check does — the server
/// re-checks both credentials and is the one that actually decides.
pub async fn share_build(
    cloud: &Cloud,
    input: &ShareInput,
    owner_token: Option<&str>,
    signed_in: bool,
) -> Result<Shared, ShareError> {
    if input.existing_id.is_some() && owner_token.is_none() && !signed_in {
        return Err(ShareError::NotOwned);
    }
    let payload = share_payload(input, owner_token);
    cloud
        .invoke::<_, Shared>("share-build", &payload)
        .await
        .map_err(|error| classify_refusal(error, input.visibility))
}

/// Change a build's visibility. Account-only: the function refuses a token-owned row outright
/// (`update-build-visibility/index.ts:88`), because visibility is the one control an anonymous
/// link-holder must not have over a row they can otherwise edit.
pub async fn update_build_visibility(
    cloud: &Cloud,
    id: &str,
    visibility: BuildVisibility,
    signed_in: bool,
) -> Result<(), ShareError> {
    if !signed_in {
        return Err(ShareError::SignInRequired);
    }
    let body = serde_json::json!({ "id": id, "visibility": visibility });
    cloud
        .invoke::<_, serde_json::Value>("update-build-visibility", &body)
        .await?;
    Ok(())
}

/// Delete a shared build. Ownership is proven by the owner token, the session, or both; the
/// server checks each and refuses 403 if neither matches.
///
/// Returns nothing on success — the caller is responsible for dropping the owner token, because
/// the token store is the UI layer's to touch and a service that reached into `localStorage`
/// would be doing it from whichever window happened to make the call.
pub async fn delete_build(
    cloud: &Cloud,
    id: &str,
    owner_token: Option<&str>,
    signed_in: bool,
) -> Result<(), ShareError> {
    if owner_token.is_none() && !signed_in {
        return Err(ShareError::NotOwned);
    }
    let mut body = serde_json::json!({ "id": id });
    if let Some(token) = owner_token {
        body.as_object_mut()
            .expect("a json! object")
            .insert("owner_token".to_string(), serde_json::Value::from(token));
    }
    cloud
        .invoke::<_, serde_json::Value>("delete-build", &body)
        .await?;
    Ok(())
}

/// What `claim-builds` did with the tokens it was handed.
#[allow(dead_code)] // Used by ClaimBuildsEntry, temporarily removed from menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Claimed {
    #[serde(default)]
    pub claimed: Vec<String>,
    #[serde(default)]
    pub failed: Vec<String>,
}

/// Attach this browser's token-owned builds to the signed-in account.
///
/// Called after a sign-in: builds shared anonymously before the user had an account become
/// theirs, so they survive a browser change. An empty token map is `Ok` with nothing claimed and
/// no call made — the beta's early return, and it matters because the alternative is a request
/// on every sign-in for the majority of users who have no anonymous builds at all.
///
/// The server caps a single call at 50 (`claim-builds/index.ts:68`) and this does not pre-check
/// it, for the same reason nothing here pre-checks a rate limit: the cap is the server's, and a
/// client copy of it would refuse a call the server might accept.
#[allow(dead_code)] // Used by ClaimBuildsEntry, temporarily removed from menu.
pub async fn claim_builds(
    cloud: &Cloud,
    owner_tokens: &[(String, String)],
    signed_in: bool,
) -> Result<Claimed, ShareError> {
    if !signed_in {
        return Err(ShareError::SignInRequired);
    }
    if owner_tokens.is_empty() {
        return Ok(Claimed::default());
    }
    let map: serde_json::Map<String, serde_json::Value> = owner_tokens
        .iter()
        .map(|(id, token)| (id.clone(), serde_json::Value::from(token.clone())))
        .collect();
    let body = serde_json::json!({ "owner_tokens": map });
    Ok(cloud.invoke::<_, Claimed>("claim-builds", &body).await?)
}

// ---- quick share: the one-click unlisted link ----------------------------------------------

/// Fingerprint a build, so an unchanged one can be re-copied without a network call.
///
/// SHA-256 of the build object, truncated to 64 bits — the beta's `fingerprintBuild`
/// (`sharedBuilds.ts:451-470`), same hash and same truncation. 64 bits is plenty against the
/// only collision that matters here: two builds by one user, in one browser, back to back.
///
/// **It will not agree with a fingerprint the beta wrote, and that is expected.** The two apps
/// hash different payloads — v4's slim shape there, v5's here — so at the cut-over every cached
/// entry reads as a miss. A miss costs exactly one `share-build` call, which updates the cached
/// row in place and rewrites the entry in this app's terms. Nothing is orphaned, which is why
/// this cache is not the compatibility contract the owner-token map is.
pub fn fingerprint_build(build_json: &serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    let canonical = build_json
        .get("build")
        .map(|build| build.to_string())
        .unwrap_or_default();
    let digest = Sha256::digest(canonical.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The name a quick-shared build is filed under when the user never gave it one.
///
/// Mirrors the beta's fallback (`sharedBuilds.ts:484-491`): an untitled build becomes
/// "Generic <Archetype> - <Primary> - <Secondary>" so a vault of one-click shares is not a page
/// of identical rows. A name the user DID choose is never touched.
pub fn quick_share_name(name: &str, archetype: &str, primary: &str, secondary: &str) -> String {
    let trimmed = name.trim();
    let untitled = trimmed.is_empty() || trimmed.eq_ignore_ascii_case("untitled build");
    if !untitled {
        return trimmed.to_string();
    }
    let generic = format!("Generic {archetype}");
    let parts: Vec<&str> = [generic.trim(), primary.trim(), secondary.trim()]
        .into_iter()
        .filter(|part| !part.is_empty() && *part != "Generic")
        .collect();
    match parts.is_empty() {
        true => "Shared Build".to_string(),
        false => parts.join(" - "),
    }
}

#[cfg(test)]
mod vault_sort_tests {
    use super::*;

    /// The tab must open with the build touched last first — the beta's `getMyBuilds` order —
    /// with the id tiebreak the page walk needs. A default that silently switched to
    /// publication order would refile a user's workspace on an update.
    #[test]
    fn the_vault_opens_in_the_order_the_beta_ships() {
        assert_eq!(VaultSort::default(), VaultSort::RecentlyEdited);
        assert_eq!(VaultSort::RecentlyEdited.order(), "updated_at.desc,id.asc");
    }

    /// Each sort is exactly the spec the server applies, and each ends in `id.asc`: the walk
    /// pages by offset, and a partial order lets the rows tied at a page boundary be skipped
    /// or handed twice between two requests.
    #[test]
    fn each_sort_is_the_spec_the_server_applies() {
        assert_eq!(VaultSort::Newest.order(), "created_at.desc,id.asc");
        assert_eq!(VaultSort::Oldest.order(), "created_at.asc,id.asc");
        assert_eq!(
            VaultSort::NameAsc.order(),
            "name.asc,updated_at.desc,id.asc"
        );
        assert_eq!(
            VaultSort::NameDesc.order(),
            "name.desc,updated_at.desc,id.asc"
        );
        for sort in [
            VaultSort::RecentlyEdited,
            VaultSort::Newest,
            VaultSort::Oldest,
            VaultSort::NameAsc,
            VaultSort::NameDesc,
        ] {
            assert!(
                sort.order().ends_with(",id.asc"),
                "{} lost its tiebreak: {}",
                sort.order(),
                sort.order()
            );
        }
    }

    /// The wire carries the chosen order beside the ownership filter, and the filter is still
    /// exactly the one `eq.` on the owning account — a sort must not be able to widen what
    /// "mine" means.
    #[test]
    fn the_vault_wire_carries_the_sort() {
        for sort in [
            VaultSort::RecentlyEdited,
            VaultSort::Newest,
            VaultSort::Oldest,
            VaultSort::NameAsc,
            VaultSort::NameDesc,
        ] {
            let (filters, order) = my_builds_wire("account-1", sort);
            assert_eq!(
                filters,
                vec![("user_id".to_string(), "eq.account-1".to_string())],
            );
            assert_eq!(order, sort.order());
        }
    }
}

#[cfg(test)]
mod vault_filter_tests {
    use super::*;

    /// One row of the shape the vault read answers with, with only the fields the filter reads
    /// set to anything: a filter that started reading a field this fixture leaves empty would
    /// fail here rather than in the app.
    fn row(
        name: &str,
        archetype: &str,
        archetype_name: &str,
        primary: &str,
        primary_name: &str,
        secondary: &str,
        secondary_name: &str,
        visibility: BuildVisibility,
    ) -> SharedBuildSummary {
        SharedBuildSummary {
            id: format!("id-{name}"),
            name: name.to_string(),
            description: String::new(),
            archetype: archetype.to_string(),
            archetype_name: archetype_name.to_string(),
            primary_set: primary.to_string(),
            primary_name: primary_name.to_string(),
            secondary_set: secondary.to_string(),
            secondary_name: secondary_name.to_string(),
            level: 50,
            author_name: String::new(),
            server: "Everlasting".to_string(),
            tags: Vec::new(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
            views: 0,
            user_id: Some("account-1".to_string()),
            visibility,
            preview_image_path: None,
            preview_template_version: None,
            portrait_url: None,
            author_handle: None,
            author_display_name: None,
            author_avatar_url: None,
        }
    }

    fn tanker() -> SharedBuildSummary {
        row(
            "Charnel",
            "tanker",
            "Tanker",
            "dark-armor",
            "Dark Armor",
            "dark-melee",
            "Dark Melee",
            BuildVisibility::Private,
        )
    }

    fn blaster() -> SharedBuildSummary {
        row(
            "Tzarina",
            "blaster",
            "Blaster",
            "fire-blast",
            "Fire Blast",
            "energy-manipulation",
            "Energy Manipulation",
            BuildVisibility::Public,
        )
    }

    /// The default filter is the tab as it shipped: every row, and the count line reads "60
    /// builds" rather than "60 of 60".
    #[test]
    fn an_unset_filter_keeps_every_row() {
        let filter = VaultFilter::default();
        assert!(filter.is_empty());
        assert!(filter.matches(&tanker()));
        assert!(filter.matches(&blaster()));
    }

    /// Text is matched term by term, so two words that are on different fields of the same row
    /// find it. A single substring would find nothing here, which is the whole reason for the
    /// split.
    #[test]
    fn every_term_must_match_somewhere_on_the_row() {
        let filter = VaultFilter {
            query: "tank dark".to_string(),
            ..VaultFilter::default()
        };
        assert!(filter.matches(&tanker()));
        assert!(!filter.matches(&blaster()));

        let filter = VaultFilter {
            query: "tank fire".to_string(),
            ..VaultFilter::default()
        };
        assert!(!filter.matches(&tanker()));
        assert!(!filter.matches(&blaster()));
    }

    /// Case is not the user's problem: a search typed in lower case finds a capitalised name,
    /// and one typed in upper case finds it too.
    #[test]
    fn text_matching_ignores_case() {
        for query in ["charnel", "CHARNEL", "ChArNeL"] {
            let filter = VaultFilter {
                query: query.to_string(),
                ..VaultFilter::default()
            };
            assert!(filter.matches(&tanker()), "{query} should find Charnel");
        }
    }

    /// The facets are independent: an archetype and a powerset from the same row both apply,
    /// and one that contradicts the row excludes it. Nothing resets when another facet is set,
    /// which is the difference from the browse tab's pickers.
    #[test]
    fn facets_narrow_together_and_never_reset_each_other() {
        let filter = VaultFilter {
            archetype: Some("tanker".to_string()),
            primary_set: Some("dark-armor".to_string()),
            ..VaultFilter::default()
        };
        assert!(filter.matches(&tanker()));
        assert!(!filter.matches(&blaster()));

        let contradictory = VaultFilter {
            archetype: Some("tanker".to_string()),
            primary_set: Some("fire-blast".to_string()),
            ..VaultFilter::default()
        };
        assert!(!contradictory.matches(&tanker()));
        assert!(!contradictory.matches(&blaster()));
    }

    /// Visibility is a facet like any other, because a vault holds all three and "which of
    /// these did I publish" is a question the bulk buttons beside the list make worth asking.
    #[test]
    fn visibility_is_a_facet() {
        let filter = VaultFilter {
            visibility: Some(BuildVisibility::Public),
            ..VaultFilter::default()
        };
        assert!(!filter.matches(&tanker()));
        assert!(filter.matches(&blaster()));
    }

    /// A tag is searchable text, so a build filed under "AFK farming" is found by typing it —
    /// the tag is drawn on the card, and a search that could not reach it would be matching on
    /// less than the user can see.
    #[test]
    fn a_tag_is_searchable() {
        let mut tagged = tanker();
        tagged.tags = vec!["AFK farming".to_string()];
        let filter = VaultFilter {
            query: "afk".to_string(),
            ..VaultFilter::default()
        };
        assert!(filter.matches(&tagged));
        assert!(!filter.matches(&tanker()));
    }

    /// Whitespace alone is not a search. A box holding one space must not empty the list, which
    /// is what a naive `contains("")` on a split would do.
    #[test]
    fn a_blank_query_is_no_query() {
        let filter = VaultFilter {
            query: "   ".to_string(),
            ..VaultFilter::default()
        };
        assert!(filter.is_empty());
        assert!(filter.matches(&tanker()));
    }
}

#[cfg(test)]
mod share_payload_tests {
    use super::*;

    fn input(preview: Option<&str>) -> ShareInput {
        ShareInput {
            name: "Charnel".to_string(),
            description: String::new(),
            archetype: "Class_Tanker".to_string(),
            archetype_name: "Tanker".to_string(),
            primary_set: "Tanker_Defense.Dark_Armor".to_string(),
            primary_name: "Dark Armor".to_string(),
            secondary_set: "Tanker_Melee.Dark_Melee".to_string(),
            secondary_name: "Dark Melee".to_string(),
            level: 50,
            author_name: String::new(),
            server: "homecoming".to_string(),
            tags: Vec::new(),
            build_json: serde_json::json!({}),
            visibility: None,
            existing_id: None,
            preview_image_base64: preview.map(str::to_string),
            portrait: PortraitChange::Keep,
        }
    }

    /// Left out means keep, so a save that never touched the portrait cannot wipe it.
    #[test]
    fn a_portrait_is_sent_only_when_the_save_changes_it() {
        let mut sent = input(None);
        assert!(share_payload(&sent, None).get("portrait_url").is_none());
        sent.portrait = PortraitChange::Set(None);
        assert_eq!(
            share_payload(&sent, None)["portrait_url"],
            serde_json::Value::Null
        );
        let url = format!("{}a.png", paragon_radios::PORTRAIT_HOST);
        sent.portrait = PortraitChange::Set(Some(url.clone()));
        assert_eq!(
            share_payload(&sent, None)["portrait_url"],
            serde_json::json!(url)
        );
    }

    /// The server stores the version a picture comes with, and reads no version as the old
    /// template. A picture sent without one would be stamped as a card this app no longer draws.
    #[test]
    fn a_picture_carries_the_template_that_drew_it() {
        let sent = share_payload(&input(Some("iVBORw0K")), None);
        assert_eq!(
            sent["preview_template_version"],
            serde_json::json!(CURRENT_PREVIEW_TEMPLATE_VERSION)
        );
        let without = share_payload(&input(None), None);
        assert!(without.get("preview_template_version").is_none());
    }
}

#[cfg(test)]
mod vault_walk_tests {
    use super::*;

    /// One row with only the identity fields set: the walk reads `id` and nothing else.
    fn summary(id: &str) -> SharedBuildSummary {
        SharedBuildSummary {
            id: id.to_string(),
            name: format!("dark-dark {id}"),
            description: String::new(),
            archetype: "tanker".to_string(),
            archetype_name: "Tanker".to_string(),
            primary_set: "tanker/dark-armor".to_string(),
            primary_name: "Dark Armor".to_string(),
            secondary_set: "tanker/dark-melee".to_string(),
            secondary_name: "Dark Melee".to_string(),
            level: 50,
            author_name: String::new(),
            server: "Everlasting".to_string(),
            tags: Vec::new(),
            created_at: "2026-05-15T00:00:00Z".to_string(),
            updated_at: "2026-05-15T00:00:00Z".to_string(),
            views: 0,
            user_id: Some("account-1".to_string()),
            visibility: BuildVisibility::Public,
            preview_image_path: None,
            preview_template_version: None,
            portrait_url: None,
            author_handle: None,
            author_display_name: None,
            author_avatar_url: None,
        }
    }

    fn ids(walk: &Walk) -> Vec<String> {
        walk.rows.iter().map(|row| row.id.clone()).collect()
    }

    /// A page that falls short of the server's total must continue, not end: ending here is
    /// exactly the reported defect — the vault drew its first thousand rows and called them
    /// every build an account owned.
    #[test]
    fn a_page_short_of_the_total_continues_rather_than_ends() {
        let mut walk = Walk::default();
        assert!(matches!(
            walk.absorb(vec![summary("a"), summary("b")], 5),
            WalkNext::More
        ));
        assert!(matches!(
            walk.absorb(vec![summary("c"), summary("d"), summary("e")], 5),
            WalkNext::Done
        ));
        assert_eq!(ids(&walk), ["a", "b", "c", "d", "e"]);
    }

    /// A row re-handled across a page boundary — what an offset walk sees under a concurrent
    /// write — is collected once. A repeated id is a repeated Dioxus key, which panics the
    /// grid; the scan still advances by what ARRIVED, so the offsets stay true to the server.
    #[test]
    fn a_re_handled_row_is_collected_once() {
        let mut walk = Walk::default();
        walk.absorb(vec![summary("a"), summary("b")], 5);
        assert!(matches!(
            walk.absorb(
                vec![summary("b"), summary("c"), summary("d"), summary("e")],
                5
            ),
            WalkNext::Done
        ));
        assert_eq!(ids(&walk), ["a", "b", "c", "d", "e"]);
        assert_eq!(
            walk.scanned, 6,
            "the scan counts arrivals, duplicates included"
        );
    }

    /// An empty page under a live total is a refusal, never a finish: stopping there would
    /// ship a short list wearing a complete list's clothes.
    #[test]
    fn an_empty_page_under_a_live_total_is_a_refusal() {
        let mut walk = Walk::default();
        match walk.absorb(Vec::new(), 5) {
            WalkNext::Refused(reason) => {
                assert!(
                    reason.contains("stopped at 0 of 5"),
                    "the refusal must carry the numbers: {reason}"
                );
            }
            other => panic!("an empty page under a live total must refuse, got {other:?}"),
        }
    }

    /// An empty page when the total is also reached is the ordinary end of a small vault.
    #[test]
    fn an_empty_page_at_a_satisfied_total_is_done() {
        let mut walk = Walk::default();
        assert!(matches!(walk.absorb(Vec::new(), 0), WalkNext::Done));
    }
}

/// Native-only test module: it binds a real TCP listener and drives `reqwest` over it, which
/// is the observable the truncation bug lived on. The mock answers like the deployed project
/// does — `Content-Range` totals beside capped pages — so the walk is graded against the
/// server's actual behaviour, not a guess of it.
#[cfg(test)]
mod vault_walk_socket_tests {
    use super::*;
    // `Config` is named nowhere else in this module, and the glob above only carries what the
    // parent imports — so the test states its own project-config dependency.
    use crate::cloud::Config;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// The rows the mock serves, as the JSON the view answers with: the columns a list read
    /// asks for and nothing else.
    fn mock_row(index: usize) -> serde_json::Value {
        serde_json::json!({
            "id": format!("build-{index:05}"),
            "name": format!("dark-dark v{}", index % 8 + 1),
            "archetype": "tanker",
            "archetype_name": "Tanker",
            "primary_set": "tanker/dark-armor",
            "primary_name": "Dark Armor",
            "secondary_set": "tanker/dark-melee",
            "secondary_name": "Dark Melee",
            "level": 50,
            "created_at": "2026-05-15T00:00:00Z",
            "updated_at": "2026-05-15T00:00:00Z",
            "visibility": "public",
        })
    }

    /// Spawn a mock PostgREST: `total` rows exist, every response is capped at `cap` rows no
    /// matter how wide the ask, and from offset `empty_from` onward the pages come back empty
    /// while the total still counts rows ahead — the lie the walk must refuse. Returns the
    /// URL to point a [`Cloud`] at. The thread serves at most 200 connections and then stops,
    /// so a walk that hangs fails the test instead of freezing the suite.
    fn spawn_mock(total: usize, cap: usize, empty_from: Option<usize>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the mock");
        let addr = listener.local_addr().expect("mock address");
        std::thread::spawn(move || {
            for stream in listener.incoming().take(200) {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut range = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    let trimmed = line.trim().to_string();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some(value) = trimmed
                        .strip_prefix("Range: ")
                        .or(trimmed.strip_prefix("range: "))
                    {
                        range = value.to_string();
                    }
                }
                let (from, to) = range
                    .split_once('-')
                    .map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)))
                    .unwrap_or((0, 0));
                let body: Vec<serde_json::Value> = if empty_from.is_some_and(|at| from >= at) {
                    Vec::new()
                } else {
                    (from..=to)
                        .filter(|index| *index < total)
                        .take(cap)
                        .map(mock_row)
                        .collect()
                };
                let served_to = from.saturating_add(body.len()).saturating_sub(1);
                let payload = serde_json::to_vec(&body).expect("mock body");
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: application/json\r\nContent-Range: {from}-{served_to}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&payload);
                let _ = stream.flush();
            }
        });
        format!("http://{addr}")
    }

    fn cloud_at(url: &str) -> Cloud {
        Cloud::new(Config::new(url, "test-anon-key")).expect("test cloud")
    }

    /// The reported account: more builds than one response may carry. The walk must drain
    /// past the server's cap — however far below the ask — and hand back every row, or the
    /// vault is back to showing "0 of 1000" to an account whose builds sit past the cut.
    #[test]
    fn the_vault_read_drains_past_a_server_that_caps_its_pages() {
        let total = 2500;
        let url = spawn_mock(total, 400, None);
        let cloud = cloud_at(&url);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        let rows = runtime
            .block_on(my_builds(&cloud, "account-1", VaultSort::RecentlyEdited))
            .expect("the walk must finish");
        assert_eq!(
            rows.len(),
            total,
            "the vault read stopped at {} of {total} rows: a capped server truncated it",
            rows.len()
        );
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for row in &rows {
            assert!(seen.insert(row.id.as_str()), "row {} arrived twice", row.id);
        }
        assert_eq!(rows.first().map(|row| row.id.as_str()), Some("build-00000"));
        assert_eq!(rows.last().map(|row| row.id.as_str()), Some("build-02499"));
    }

    /// A server that counts rows ahead and then hands none back must surface as an error,
    /// never as a quietly short vault. The empty page lands exactly on a page boundary, so
    /// the refusal's numbers are the ones a reader can check by hand.
    #[test]
    fn an_empty_page_under_a_live_total_fails_the_read_loudly() {
        let url = spawn_mock(2500, 400, Some(1200));
        let cloud = cloud_at(&url);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        let outcome = runtime.block_on(my_builds(&cloud, "account-1", VaultSort::RecentlyEdited));
        match outcome {
            Err(CloudError::Decode { detail, .. }) => assert!(
                detail.contains("stopped at 1200 of 2500"),
                "the refusal must carry the numbers: {detail}"
            ),
            other => panic!("an empty page under a live total must fail the read, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod list_columns_tests {
    use super::LIST_COLUMNS;

    /// The columns of the last `CREATE VIEW shared_builds_with_author` in the server's schema.
    fn view_columns() -> Vec<String> {
        let schema = include_str!("../../../../supabase/schema.sql");
        let start = schema
            .rfind("CREATE VIEW shared_builds_with_author")
            .expect("the view is in schema.sql");
        let view = &schema[start..];
        let select =
            &view[view.find("SELECT").unwrap() + 6..view.find("FROM shared_builds b").unwrap()];
        select
            .split(',')
            .map(|column| {
                column
                    .split_whitespace()
                    .last()
                    .unwrap()
                    .trim_start_matches("b.")
                    .to_string()
            })
            .collect()
    }

    /// Asking for a column the view lacks fails every list read; leaving one out means no card
    /// ever sees it. Only the build itself stays off the list.
    #[test]
    fn the_list_asks_for_every_view_column_but_the_build() {
        let wanted: Vec<String> = view_columns()
            .into_iter()
            .filter(|c| c != "build_json")
            .collect();
        let asked: Vec<&str> = LIST_COLUMNS.split(',').collect();
        assert_eq!(asked, wanted);
    }
}
