//! The enhancement list — the build as a shopping list.
//!
//! A finished build is a plan to buy things. This is that plan: every slotted piece, grouped
//! with its count, plus the two consumables the slotting implies — a Catalyst for each piece
//! that has to be attuned, and an Enhancement Booster for each level a piece is boosted by.
//! The beta's `EnhancementListModal`, with the auction-price column the beta built and never
//! switched on.
//!
//! # What makes two pieces one row
//!
//! A row is a PURCHASE, and two copies belong on it only when buying one is buying the other.
//! So the grouping key is the piece's identity plus every axis that changes what you buy: its
//! craft level, whether it is attuned, and how far it is boosted. The beta keys on set + piece
//! name alone, which puts a level-25 and a level-50 common IO on one line — two different items
//! on the auction house, counted as one thing to acquire.
//!
//! Splitting on those axes is also what makes the two consumable counts EXACT. Under the beta's
//! coarser key a group holds a mix of boosted and unboosted copies, so ticking one off can only
//! scale the group's boosters proportionally and round — a guess about which copy you bought.
//! Here a group's copies are identical by construction, so `remaining × per-copy` is the answer
//! and nothing is rounded.
//!
//! # The two consumables are read from the data, not from the flag
//!
//! **Catalysts.** `attuned` is true of two different things: a piece the user chose to attune,
//! and a piece from a set that is attuned by nature — [`IoSet::max_level`] `<= 1`, the ATO and
//! event sets. The second kind never consumed a Catalyst. Counting the flag (as the beta does)
//! bills the user for one per ATO piece in the build.
//!
//! **Boosters.** `boost` is a booster combine on an IO and a signed relative level on an SO or a
//! Hamidon ([`Enhancement::boost`]) — one field, two mechanics, told apart by the kind. Summing
//! it across kinds is how the beta's list reaches a build that needs −3 boosters.
//!
//! # Ticking off
//!
//! Clicking a row marks one copy acquired; clicking a finished row clears it. Buying a build
//! takes more than one sitting, so the ticks live on the build
//! ([`CharacterState::enhancement_acquired`]): each one is an undo step, the autosave keeps it,
//! and a saved `.skif` carries it. A share does not.
//!
//! A tick is keyed by the piece as the file states it ([`purchase_key`]), not by its display
//! name, because a build reopened from a file comes back with its display names empty.
//!
//! # Two orders
//!
//! The list reads in two orders for two jobs. By set is how you shop: one row per thing to buy,
//! however many powers it ends up in. By power is how you slot: each power in the order it is
//! taken, with what goes into it — "level 1 Fire Shield: 3 Aegis, 1 Steadfast…" — so placing a
//! power's pieces is one look rather than a hunt through every set heading.
//!
//! Both read the one tick map. A purchase in several powers is one key there, so the power view
//! hands its ticks out in level order: the copies you own go to the earliest powers that want
//! them. That is a reading of the count, not a record of which power a copy was bought for —
//! nothing records that, and nothing needs to.
//!
//! # Prices
//!
//! On a Homecoming build each row is priced from recent auction house sales
//! ([`crate::cloud::auction`]), and the header totals what is still to buy. The auction house
//! sells set pieces, specials, catalysts and boosters under the keys the proxy reads, so those
//! are what is priced; commons and origins are not, and the hint says so rather than leaving
//! a total that quietly means less than it looks.
//!
//! A set piece with no recent sales is not a zero. It is left out of the total and counted
//! beside it, because a total that silently skips the rare pieces is lowest exactly where the
//! build is most expensive.
//!
//! The request is keyed on the FULL list, not what is left of it, so ticking a row off reprices
//! nothing — it moves a row's share from one side of the `remaining / total` to the other.
//!
//! The clipboard carries what is on screen, remaining counts and all. A copy button that
//! silently exports the full list while the surface shows a half-finished one is a small lie of
//! exactly the kind this codebase keeps paying for.

use crate::build_session::BuildSession;
use crate::cloud::account::Account;
use crate::cloud::auction::{self, PriceRow};
use crate::data_source;
use crate::enhancement_tools::{craft_level_for, CraftLevel};
use crate::floating::FloatingPanel;
use crate::naming;
use crate::picker_defaults::CraftBand;
use crate::shell::Db;
use coh_data::boost_index::{BoostEntry, BoostIndex};
use coh_data::io_acquisition::{IoAcquisition, IoRoute};
use coh_data::{CharacterState, Enhancement, EnhancementKind, PowerDatabase};
use dioxus::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Whether each crafted piece prints its `Invention Table — ...` materials line in the List view
/// and in Copy the list. A preference about the reader, kept across reloads on the same
/// localStorage channel as the other stores; on by default, matching the list as it shipped.
const KEY_ENH_MATERIALS_PER_PIECE: &str = "sk-enh-materials-per-piece";

fn persist_materials_per_piece(on: bool) {
    let Ok(json) = serde_json::to_string(&on) else {
        return;
    };
    let js = format!(
        "try {{ localStorage.setItem({KEY_ENH_MATERIALS_PER_PIECE:?}, {json:?}); }} catch (_) {{}}"
    );
    crate::storage::commit(js);
}

async fn load_materials_per_piece() -> Option<bool> {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_ENH_MATERIALS_PER_PIECE:?}); }} catch (_) {{ return null; }}"
    );
    let value = document::eval(&js).await.ok()?;
    let text = value.as_str()?;
    serde_json::from_str(text).ok()
}

// ============================================================
// The list.
// ============================================================

/// Which run of the list a section sits in. The variant order IS the order on screen: set
/// pieces first, because they are what a build is planned around and what costs the most to
/// assemble, then the commons, then the origin families, then the vendor tiers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum SectionRank {
    IoSet,
    Generic,
    Special,
    Origin,
}

/// One purchasable line: a piece, in one configuration, and how many of it the build wants.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    /// The piece's [`purchase_key`]: stable across rebuilds of the list, so a tick survives an
    /// edit to an unrelated power, and across a save and reopen.
    pub key: String,
    /// The piece's own name. The set name is the section heading, not part of this.
    pub label: String,
    /// The by-set heading this piece sits under — its set, special family or vendor tier. The
    /// power view prints it on the row, because there the heading is the power.
    pub group: String,
    /// What distinguishes this configuration from another of the same piece
    /// ([`naming::enhancement_qualifiers`]).
    pub qualifiers: Vec<String>,
    pub count: usize,
    /// Catalysts one copy needs: 1 for a piece the user attuned, 0 otherwise.
    pub catalysts_each: usize,
    /// Enhancement Boosters one copy needs.
    pub boosters_each: usize,
    /// This piece names an IO set the loaded dataset does not carry, so whether it is attuned
    /// by nature — and therefore whether it needs a Catalyst — cannot be answered. Surfaced
    /// rather than guessed either way (Rule 1).
    pub set_unresolved: bool,
    /// What the auction house calls this piece, or `None` when it is not priced: not a set
    /// piece or special, not a Homecoming build, or a piece the boost index cannot name
    /// ([`auction::identifier_for`]).
    pub auction_id: Option<String>,
    /// The routes the dataset's own recipe data states for this piece
    /// ([`acquisition_paths`]): the craft at its level, or an attuned piece's level-1
    /// attunement and vendor rows. Empty when the dataset states none — which includes the
    /// specials and origins, pieces no lookup names a recipe for.
    pub acquisition: Vec<IoRoute>,
}

impl Item {
    /// The row as one line of text, at whatever count the caller is showing. `with_group`
    /// names the set too, for the view whose headings are powers.
    fn line(&self, count: usize, with_group: bool) -> String {
        let mut line = if with_group {
            format!("{count}x {}: {}", self.group, self.label)
        } else {
            format!("{count}x {}", self.label)
        };
        if !self.qualifiers.is_empty() {
            line.push_str(&format!(" ({})", self.qualifiers.join(", ")));
        }
        if self.set_unresolved {
            line.push_str(" — set not in this dataset");
        }
        line
    }
}

/// One heading and the rows under it — an IO set, the commons, a special family, a vendor tier.
#[derive(Clone, PartialEq, Debug)]
pub struct Section {
    pub heading: String,
    pub items: Vec<Item>,
}

/// Everything the build wants, grouped.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ShoppingList {
    pub sections: Vec<Section>,
    /// Every slotted piece, counted once — the figure the header's `remaining/total` is out of.
    pub total_pieces: usize,
    /// The build is on a dataset the auction house prices and the dataset can name its pieces.
    pub priced: bool,
}

/// The axes that make two copies the same purchase. Ordering is the on-screen order, so the
/// grouping map's own iteration is the sort.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct GroupKey {
    rank: SectionRank,
    heading: String,
    /// Where the piece sits in its set. Set pieces list in set order rather than alphabetically,
    /// because that is the order the picker and the set-bonus tooltip both show them in; every
    /// other kind leaves it 0 and sorts by name.
    piece_num: u8,
    label: String,
    /// `None` is a real state, not a missing level: an attuned piece has no craft level, and a
    /// piece with no stored level defers to the build's global IO level.
    level: Option<u8>,
    attuned: bool,
    boost: i8,
    /// Last, so it only ever splits a row the display fields would have merged, never reorders.
    purchase: String,
}

impl ShoppingList {
    /// Every enhancement in the build, grouped.
    ///
    /// Walks [`CharacterState::all_selected`] rather than naming the buckets, so a pick that
    /// lives somewhere the beta's five-bucket walk did not reach — a granted inherent — is on
    /// the list like any other.
    ///
    /// `acquisition` is the dataset's IO-acquisition map, `None` until the list's lazy load
    /// lands; rows then carry no paths, and say nothing rather than guess.
    pub fn build(
        build: &CharacterState,
        database: &PowerDatabase,
        acquisition: Option<&IoAcquisition>,
    ) -> Self {
        let mut groups: std::collections::BTreeMap<GroupKey, Item> =
            std::collections::BTreeMap::new();
        let mut total_pieces = 0;
        let index = database
            .boost_index
            .as_ref()
            .filter(|_| auction::prices_dataset(database.dataset_id()));

        for power in build.all_selected() {
            for enhancement in power.slots.iter().flatten() {
                total_pieces += 1;
                let (key, item) = describe(enhancement, build.level, database, index, acquisition);
                groups
                    .entry(key)
                    .and_modify(|existing| existing.count += 1)
                    .or_insert(item);
            }
        }

        let mut sections: Vec<Section> = Vec::new();
        for (key, item) in groups {
            match sections.last_mut() {
                Some(section) if section.heading == key.heading => section.items.push(item),
                _ => sections.push(Section {
                    heading: key.heading,
                    items: vec![item],
                }),
            }
        }

        ShoppingList {
            sections,
            total_pieces,
            priced: index.is_some(),
        }
    }

    fn items(&self) -> impl Iterator<Item = &Item> {
        self.sections
            .iter()
            .flat_map(|section| section.items.iter())
    }

    /// How many of each row are ticked off, row for row with [`Self::sections`].
    fn shares(&self, acquired: &Acquired) -> Vec<Vec<usize>> {
        self.sections
            .iter()
            .map(|section| {
                section
                    .items
                    .iter()
                    .map(|item| acquired_count(acquired, item))
                    .collect()
            })
            .collect()
    }

    /// How many copies of one purchase the whole build wants — what a stored tick count is
    /// capped at.
    fn wanted(&self, key: &str) -> usize {
        self.items()
            .find(|item| item.key == key)
            .map_or(0, |item| item.count)
    }
}

/// The same pieces as [`ShoppingList`], under the power each is slotted in.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct PowerList {
    pub sections: Vec<Section>,
}

impl PowerList {
    /// One section per power with anything slotted, in the order the powers are taken. Ties —
    /// two powers at one level, or the level-0 auto grants — keep the build's own bucket order,
    /// which is the order the planner draws them in.
    pub fn build(
        build: &CharacterState,
        database: &PowerDatabase,
        acquisition: Option<&IoAcquisition>,
    ) -> Self {
        let index = database
            .boost_index
            .as_ref()
            .filter(|_| auction::prices_dataset(database.dataset_id()));

        let mut powers: Vec<_> = build
            .all_selected()
            .filter(|power| power.slots.iter().flatten().next().is_some())
            .collect();
        powers.sort_by_key(|power| power.level);

        let sections = powers
            .into_iter()
            .map(|power| {
                let mut groups: BTreeMap<GroupKey, Item> = BTreeMap::new();
                for enhancement in power.slots.iter().flatten() {
                    let (key, item) =
                        describe(enhancement, build.level, database, index, acquisition);
                    groups
                        .entry(key)
                        .and_modify(|existing| existing.count += 1)
                        .or_insert(item);
                }
                // The internal name is the fallback for the reason `naming::power_label` gives.
                let name = database
                    .resolve_power(&power.powerset, &power.internal_name)
                    .map_or_else(|| power.internal_name.clone(), |def| def.name.clone());
                Section {
                    heading: if power.level == 0 {
                        name
                    } else {
                        format!("Level {} · {name}", power.level)
                    },
                    items: groups.into_values().collect(),
                }
            })
            .collect();
        PowerList { sections }
    }

    /// How many of each row are ticked off. A purchase's ticks go to its rows in list order —
    /// the earliest power first — and never past what the build wants of it in all.
    fn shares(&self, acquired: &Acquired, list: &ShoppingList) -> Vec<Vec<usize>> {
        let mut left: HashMap<&str, usize> = HashMap::new();
        self.sections
            .iter()
            .map(|section| {
                section
                    .items
                    .iter()
                    .map(|item| {
                        let pool = left.entry(item.key.as_str()).or_insert_with(|| {
                            acquired
                                .get(&item.key)
                                .map_or(0, |count| *count as usize)
                                .min(list.wanted(&item.key))
                        });
                        let share = (*pool).min(item.count);
                        *pool -= share;
                        share
                    })
                    .collect()
            })
            .collect()
    }
}

/// Which order the list reads in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ListOrder {
    #[default]
    BySet,
    ByPower,
}

impl ListOrder {
    const ALL: [ListOrder; 2] = [ListOrder::BySet, ListOrder::ByPower];

    fn label(self) -> &'static str {
        match self {
            ListOrder::BySet => "By set",
            ListOrder::ByPower => "By power",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            ListOrder::BySet => "One row per thing to buy — for shopping",
            ListOrder::ByPower => "Each power in level order, with what goes in it — for slotting",
        }
    }
}

/// One slotted piece as its group key and the row it opens.
fn describe(
    enhancement: &Enhancement,
    character_level: u8,
    database: &PowerDatabase,
    index: Option<&BoostIndex>,
    acquisition: Option<&IoAcquisition>,
) -> (GroupKey, Item) {
    let label = naming::enhancement_name(enhancement).to_string();
    let qualifiers = naming::enhancement_qualifiers(enhancement);

    let (rank, heading, piece_num, set_unresolved, inherently_attuned) = match &enhancement.kind {
        EnhancementKind::IoSet {
            set_id,
            set_name,
            piece_num,
            ..
        } => {
            let set = database
                .io_sets
                .as_ref()
                .and_then(|catalog| catalog.get(set_id));
            let name = if !set_name.is_empty() {
                set_name.clone()
            } else {
                set.map_or_else(|| set_id.clone(), |set| set.name.clone())
            };
            // The category is what the auction house files the set under, so it's what you
            // search by. An unresolved set has none to show.
            let heading = match set.map(|set| set.set_type.as_str()) {
                Some(category) if !category.is_empty() => format!("{name} - {category}"),
                _ => name,
            };
            (
                SectionRank::IoSet,
                heading,
                *piece_num,
                set.is_none(),
                set.is_some_and(|set| set.attuned_only),
            )
        }
        EnhancementKind::GenericIo { .. } => (
            SectionRank::Generic,
            "Generic IOs".to_string(),
            0,
            false,
            false,
        ),
        EnhancementKind::Special { category, .. } => (
            SectionRank::Special,
            special_family_label(category, database),
            0,
            false,
            false,
        ),
        EnhancementKind::Origin { tier, .. } => (
            SectionRank::Origin,
            format!("{tier} Enhancements"),
            0,
            false,
            false,
        ),
    };

    // A booster is a thing you buy; a relative level is where you happen to be standing.
    let boosters_each = match &enhancement.kind {
        EnhancementKind::IoSet { .. } | EnhancementKind::GenericIo { .. } => {
            usize::try_from(enhancement.boost).unwrap_or(0)
        }
        EnhancementKind::Special { .. } | EnhancementKind::Origin { .. } => 0,
    };

    let catalysts_each = usize::from(enhancement.attuned && !inherently_attuned && !set_unresolved);

    let purchase = purchase_key(enhancement);
    let key = GroupKey {
        rank,
        heading: heading.clone(),
        piece_num,
        label: label.clone(),
        level: enhancement.level.map(|level| level.get()),
        attuned: enhancement.attuned,
        boost: enhancement.boost,
        purchase: purchase.clone(),
    };
    let item = Item {
        key: purchase,
        label,
        group: heading,
        qualifiers,
        count: 1,
        catalysts_each,
        boosters_each,
        set_unresolved,
        auction_id: index.and_then(|index| {
            auction::identifier_for(enhancement, enhancement.level, character_level, index)
        }),
        acquisition: acquisition
            .map(|map| acquisition_paths(enhancement, character_level, database, map))
            .unwrap_or_default(),
    };
    (key, item)
}

/// How the dataset's own recipe data delivers one slotted piece: the routes the dataset
/// states for the piece's record.
///
/// A set piece joins through the boost index to the record the auction column names —
/// [`BoostIndex::io_set_records`] narrowed by the piece's attunement, the same narrowing
/// [`auction::identifier_for`] applies, refusing rather than guessing when none matches —
/// and a common through its level-scaling template ([`BoostIndex::common_io_template`]).
/// The record's routes are then read at the piece's own craft level: its stored level, or
/// the build's when it defers, through the planner's clamps ([`craft_level_for`]), so a
/// piece cannot be read from one level's recipe here and re-crafted at another there. A
/// crafted piece whose level states no recipe lists none, honestly, rather than borrowing
/// a neighbour's.
///
/// An attuned piece carries no craft level; the dataset states its routes — the alt-table
/// attunement row and, where it states one, a vendor's — at level 1, and a handful of
/// records repeat the same empty alt-table row once per craft level (246 such rows in every
/// dataset, none stating materials), which the level-1 read reads past.
///
/// Specials and origins list none: the routes the dataset holds for them (the prestige
/// family's empty influence rows; the ticket stores' rows, which no lookup names a piece
/// for) are not pieces this join can reach, and a guess would be a lie.
pub fn acquisition_paths(
    enhancement: &Enhancement,
    character_level: u8,
    database: &PowerDatabase,
    acquisition: &IoAcquisition,
) -> Vec<IoRoute> {
    let Some(index) = database.boost_index.as_ref() else {
        return Vec::new();
    };
    let routes = match &enhancement.kind {
        EnhancementKind::IoSet {
            set_id, piece_num, ..
        } => {
            let record = index
                .io_set_records(set_id, *piece_num)
                .iter()
                .find(|name| {
                    matches!(
                        index.get(name),
                        Some(BoostEntry::IoSet { attuned, .. }) if *attuned == enhancement.attuned
                    )
                });
            let Some(record) = record else {
                return Vec::new();
            };
            let Some(routes) = acquisition.routes(record) else {
                return Vec::new();
            };
            routes
        }
        EnhancementKind::GenericIo { stat, .. } => {
            let Ok(record) = index.common_io_template(stat) else {
                return Vec::new();
            };
            let Some(routes) = acquisition.routes(record) else {
                return Vec::new();
            };
            routes
        }
        EnhancementKind::Special { .. } | EnhancementKind::Origin { .. } => return Vec::new(),
    };

    if enhancement.attuned {
        return routes
            .iter()
            .filter(|route| route.level == 1)
            .cloned()
            .collect();
    }
    let Some(level) = effective_craft_level(enhancement, character_level, database) else {
        return Vec::new();
    };
    routes
        .iter()
        .filter(|route| route.level == level)
        .cloned()
        .collect()
}

/// The craft level to read a piece's routes at: its own, or the build's when it defers —
/// resolved through [`craft_level_for`], the picker's and the re-level tool's own rule, so
/// the list and the tool never disagree about what a piece is. `None` when the piece
/// carries no craft level to read or the dataset states no band.
fn effective_craft_level(
    enhancement: &Enhancement,
    character_level: u8,
    database: &PowerDatabase,
) -> Option<u32> {
    let band = CraftBand::from_boost_index(database.boost_index.as_ref())?;
    // The deferral resolves to the build's level, the way the calc resolves it.
    let requested = enhancement
        .level
        .map_or(character_level, |level| level.get());
    match craft_level_for(enhancement, requested, &band, database.io_sets.as_ref()) {
        CraftLevel::At(level) => Some(u32::from(level.get())),
        // A set the dataset does not carry: no band to clamp into, so the piece's own level
        // stands and the route table either states one at it or does not.
        CraftLevel::Unresolved => Some(u32::from(requested)),
        CraftLevel::Skip => None,
    }
}

/// One acquisition route as the line a person reads: the workshop, what it asks for by
/// name, and what it costs. `None` when the route states nothing a person can act on —
/// the attunement rows state no materials and no currency, and the row's own catalyst
/// count already tells that story.
fn route_line(route: &IoRoute) -> Option<String> {
    if route.ingredients.is_empty() && route.cost.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if !route.workshops.is_empty() {
        parts.push(
            route
                .workshops
                .iter()
                .map(|workshop| naming::workshop_label(workshop).to_string())
                .collect::<Vec<_>>()
                .join(" / "),
        );
    }
    if !route.ingredients.is_empty() {
        parts.push(
            route
                .ingredients
                .iter()
                .map(|(id, amount)| format!("{} {amount}", naming::salvage_name(id)))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if !route.cost.is_empty() {
        // The creation cost is influence, as the recipe states it; a figure that does not
        // parse prints whole rather than being dropped.
        parts.push(format!(
            "{} influence",
            route
                .cost
                .iter()
                .map(|cost| cost
                    .parse::<i64>()
                    .map_or_else(|_| cost.clone(), auction::format_influence))
                .collect::<Vec<_>>()
                .join(" + ")
        ));
    }
    Some(parts.join(" — "))
}

/// The routes as distinct lines of text, in the order the dataset states them: two recipes
/// that read alike are one line, not two.
fn route_lines(acquisition: &[IoRoute]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for route in acquisition {
        if let Some(line) = route_line(route) {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    lines
}

/// The store tables: the workshops whose rows state currency rather than salvage. The
/// vocabulary is the dataset's own and closed — an attuned piece's vendor row sits on one of
/// these per fork (`Worktable_HAM` on Rebirth and Thunderspy) — and a table outside the list
/// states nothing this aggregate knows how to read, so it contributes nothing, the way the
/// attunement row states no materials.
const STORE_WORKSHOPS: [&str; 7] = [
    "Worktable_Merit",
    "Worktable_Ticket",
    "Worktable_AstralMerit",
    "Worktable_PVPMerit",
    "Worktable_VigilanteMerit",
    "Worktable_Influence",
    "Worktable_HAM",
];

/// One row of the Materials block: how much of one salvage, or one store currency, the
/// remaining pieces ask for, named as players write it — and whether the owner has ordered it
/// in the game and clicked it off.
#[derive(Clone, PartialEq, Debug)]
struct MaterialRow {
    name: String,
    /// What was ordered once crossed off; what is still to order before that.
    count: i64,
    /// True for a store currency (merit, ticket); false for salvage.
    currency: bool,
    /// The owner placed the order in the game and clicked the row off.
    done: bool,
}

/// What the remaining pieces ask for, totalled: the salvage of every remaining crafted copy
/// plus the vendor currency an attuned piece states, salvage rows first and store-currency
/// rows after, each by count descending then name ascending — the order a shopping trip reads
/// in. A crafted piece contributes its one salvage set times its remaining copies: the dataset
/// states duplicate recipe rows at the same level with the same salvage at two costs, and a
/// piece is crafted once, so each distinct set counts once. Ticks subtract through the list's
/// own remaining arithmetic. A crossed-off material — ordered in the game, clicked off — shows
/// what was ordered and sorts after the open rows of its kind; an over-ordered entry survives
/// the need shrinking, the way the piece ticks do.
fn material_totals(
    list: &ShoppingList,
    acquired: &Acquired,
    bought: &Acquired,
) -> Vec<MaterialRow> {
    let mut salvage: BTreeMap<String, i64> = BTreeMap::new();
    let mut currency: BTreeMap<String, i64> = BTreeMap::new();
    for section in &list.sections {
        for item in &section.items {
            let remaining = (item.count - acquired_count(acquired, item)) as i64;
            if remaining == 0 {
                continue;
            }
            let mut seen: BTreeSet<Vec<(String, i64)>> = BTreeSet::new();
            for route in &item.acquisition {
                let workshop = route.workshops.first().map(String::as_str).unwrap_or("");
                let is_store = STORE_WORKSHOPS.contains(&workshop);
                if workshop != "Worktable_Invention" && !is_store {
                    continue;
                }
                let ing: Vec<(String, i64)> = route
                    .ingredients
                    .iter()
                    .map(|(id, amount)| (id.clone(), *amount as i64))
                    .collect();
                if ing.is_empty() || !seen.insert(ing.clone()) {
                    continue;
                }
                let into = if is_store {
                    &mut currency
                } else {
                    &mut salvage
                };
                for (id, amount) in ing {
                    *into.entry(naming::salvage_name(&id)).or_default() += amount * remaining;
                }
            }
        }
    }
    let rows = |map: BTreeMap<String, i64>, currency: bool| {
        let mut rows: Vec<MaterialRow> = map
            .into_iter()
            .map(|(name, needed)| {
                let ordered = bought.get(&name).map_or(0, |n| *n as i64);
                let done = ordered >= needed;
                MaterialRow {
                    name,
                    // A crossed-off row shows what was ordered; an open one shows what is
                    // left to order, so a part-ordered material counts down as orders land.
                    count: if done { needed } else { needed - ordered },
                    currency,
                    done,
                }
            })
            .collect();
        rows.sort_by(|a, b| {
            a.done
                .cmp(&b.done)
                .then_with(|| b.count.cmp(&a.count))
                .then_with(|| a.name.cmp(&b.name))
        });
        rows
    };
    let mut out = rows(salvage, false);
    out.extend(rows(currency, true));
    out
}

/// One piece, in one configuration, spelled from the fields the `.skif` writes for it — so the
/// key a tick was saved under is the key the reopened build produces.
fn purchase_key(enhancement: &Enhancement) -> String {
    let piece = match &enhancement.kind {
        EnhancementKind::IoSet {
            set_id, piece_num, ..
        } => format!("set:{set_id}:{piece_num}"),
        EnhancementKind::GenericIo { stat, .. } => format!("generic:{stat}"),
        EnhancementKind::Special { .. } => format!("special:{}", enhancement.id),
        EnhancementKind::Origin { tier, stat, .. } => format!("origin:{tier}:{stat}"),
    };
    let level = enhancement
        .level
        .map(|level| level.get().to_string())
        .unwrap_or_default();
    format!(
        "{piece}|{level}|{}|{}",
        u8::from(enhancement.attuned),
        enhancement.boost
    )
}

/// A special family's display label, from the catalog's own family list — the same labels the
/// picker's tabs carry, so the list and the picker cannot name a family differently. The raw
/// tag is the fallback, for the reason every fallback here is the id.
fn special_family_label(category: &str, database: &PowerDatabase) -> String {
    database
        .enhancements
        .as_ref()
        .and_then(|catalog| {
            catalog
                .special_families()
                .into_iter()
                .find(|(_, tag, _)| *tag == category)
                .map(|(label, _, _)| label.to_string())
        })
        .unwrap_or_else(|| category.to_string())
}

// ============================================================
// What is left to buy.
// ============================================================

/// How many of each row the user has ticked off, keyed by [`Item::key`] — the build's own map.
type Acquired = BTreeMap<String, u32>;

/// The three running totals under the header, over the rows still outstanding.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Outstanding {
    pieces: usize,
    catalysts: usize,
    boosters: usize,
}

impl ShoppingList {
    /// What is still to be acquired. `acquired` empty is the whole list.
    fn outstanding(&self, acquired: &Acquired) -> Outstanding {
        let mut out = Outstanding::default();
        for item in self.items() {
            let remaining = item.count - acquired_count(acquired, item);
            out.pieces += remaining;
            out.catalysts += remaining * item.catalysts_each;
            out.boosters += remaining * item.boosters_each;
        }
        out
    }

    /// The list as text, at the counts on screen. Finished rows are dropped rather than struck
    /// through: strikethrough is a mark this destination does not have, and a line that says
    /// `0x` reads as an item you need none of rather than one you already own.
    ///
    /// `sections` and `shares` are whichever view is on screen; the footer is the whole build's
    /// either way.
    fn to_text(
        &self,
        acquired: &Acquired,
        bought: &Acquired,
        prices: Option<&Prices>,
        sections: &[Section],
        shares: &[Vec<usize>],
        with_group: bool,
        with_routes: bool,
    ) -> String {
        let mut lines: Vec<String> = Vec::new();
        for (section, shares) in sections.iter().zip(shares) {
            let live: Vec<(&Item, usize)> = section
                .items
                .iter()
                .zip(shares)
                .map(|(item, share)| (item, item.count - share))
                .filter(|(_, remaining)| *remaining > 0)
                .collect();
            if live.is_empty() {
                continue;
            }
            lines.push(section.heading.clone());
            for (item, remaining) in live {
                let mut line = format!("  {}", item.line(remaining, with_group));
                if let Some(RowPrice::Each(each)) = prices.and_then(|prices| item.price(prices)) {
                    let cost = auction::format_influence(each * remaining as i64);
                    line.push_str(&format!(" — ~{cost}"));
                }
                lines.push(line);
                // The routes on screen, under the row they belong to: the copy carries what
                // is shown, for the reason the clipboard note at the top of this file gives.
                if with_routes {
                    for route in route_lines(&item.acquisition) {
                        lines.push(format!("      {route}"));
                    }
                }
            }
            lines.push(String::new());
        }

        // The Materials block after the rows, in the block's own order: one paste carries the
        // whole shopping trip, pieces and materials alike. A crossed-off material carries its
        // x, so the paste says what is still to get as well as what the build asked for.
        let materials = material_totals(self, acquired, bought);
        if !materials.is_empty() {
            lines.push("Materials".to_string());
            for row in &materials {
                if row.done {
                    lines.push(format!("  x {} {}", row.count, row.name));
                } else {
                    lines.push(format!("  {} {}", row.count, row.name));
                }
            }
            lines.push(String::new());
        }

        let out = self.outstanding(acquired);
        lines.push(format!("Catalysts needed: {}", out.catalysts));
        lines.push(format!("Enhancement Boosters needed: {}", out.boosters));
        if let Some(prices) = prices {
            let cost = self.cost(acquired, prices);
            let mut line = format!(
                "Estimated influence: ~{}",
                auction::format_influence(cost.remaining)
            );
            if cost.unpriced > 0 {
                line.push_str(&format!(" (plus {} with no recent sales)", cost.unpriced));
            }
            lines.push(line);
        }
        lines.join("\n")
    }
}

/// How many copies of a row are ticked off, never more than the row holds — an edit to the
/// build can shrink a row under its own tick count, and the stored count is kept for when it
/// grows back.
fn acquired_count(acquired: &Acquired, item: &Item) -> usize {
    acquired
        .get(&item.key)
        .map_or(0, |count| *count as usize)
        .min(item.count)
}

/// Puts one row's ticked copies back on the list. The stored count is capped at what the build
/// wants before the row's share comes off it, so clearing a by-set row — whose share is the
/// whole capped count — empties the entry even when an edit shrank the row under it.
fn put_back(acquired: &mut Acquired, key: &str, share: usize, wanted: usize) {
    let stored = acquired
        .get(key)
        .map_or(0, |count| *count as usize)
        .min(wanted);
    let left = stored.saturating_sub(share);
    if left == 0 {
        acquired.remove(key);
    } else {
        acquired.insert(key.to_string(), left as u32);
    }
}

// ============================================================
// What it costs.
// ============================================================

/// Recent-sales rows by auction identifier, as [`auction::fetch_prices`] answers them.
type Prices = HashMap<String, Option<PriceRow>>;

/// A row's price, as the row draws it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum RowPrice {
    /// One copy's estimate, in influence.
    Each(i64),
    /// The auction house sells this piece and has no recent sales of it to go on.
    NoSales,
}

/// The influence still to spend and the whole build's worth, over everything that had a price.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Cost {
    remaining: i64,
    total: i64,
    /// Outstanding pieces, catalysts and boosters left out of `remaining` for want of sales.
    unpriced: usize,
}

fn unit_price(prices: &Prices, identifier: &str) -> Option<i64> {
    prices
        .get(identifier)
        .and_then(Option::as_ref)
        .and_then(PriceRow::estimate)
}

impl Item {
    /// `None` for a row the auction house does not price at all, which draws nothing.
    fn price(&self, prices: &Prices) -> Option<RowPrice> {
        let identifier = self.auction_id.as_deref()?;
        Some(unit_price(prices, identifier).map_or(RowPrice::NoSales, RowPrice::Each))
    }
}

impl ShoppingList {
    /// Everything to ask the auction house about: every priced piece, plus the two materials
    /// when the build needs any. Read off the full list so a tick never changes the request.
    fn auction_identifiers(&self) -> Vec<String> {
        if !self.priced {
            return Vec::new();
        }
        let full = self.outstanding(&Acquired::new());
        let mut identifiers: Vec<String> = self
            .items()
            .filter_map(|item| item.auction_id.clone())
            .collect();
        if full.catalysts > 0 {
            identifiers.push(auction::CATALYST_IDENTIFIER.to_string());
        }
        if full.boosters > 0 {
            identifiers.push(auction::BOOSTER_IDENTIFIER.to_string());
        }
        identifiers
    }

    fn cost(&self, acquired: &Acquired, prices: &Prices) -> Cost {
        let mut cost = Cost::default();
        for item in self.items() {
            let remaining = item.count - acquired_count(acquired, item);
            match item.price(prices) {
                Some(RowPrice::Each(each)) => {
                    cost.remaining += each * remaining as i64;
                    cost.total += each * item.count as i64;
                }
                Some(RowPrice::NoSales) => cost.unpriced += remaining,
                None => {}
            }
        }

        let out = self.outstanding(acquired);
        let full = self.outstanding(&Acquired::new());
        for (identifier, remaining, total) in [
            (auction::CATALYST_IDENTIFIER, out.catalysts, full.catalysts),
            (auction::BOOSTER_IDENTIFIER, out.boosters, full.boosters),
        ] {
            match unit_price(prices, identifier) {
                Some(each) => {
                    cost.remaining += each * remaining as i64;
                    cost.total += each * total as i64;
                }
                None => cost.unpriced += remaining,
            }
        }
        cost
    }
}

// ============================================================
// The modal.
// ============================================================

/// Which face of the list the panel shows: the shopping rows, or the Materials block. The
/// totals stay above both and "Copy the list" carries both, whichever face is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum ListTab {
    #[default]
    List,
    Materials,
}

impl ListTab {
    const ALL: [ListTab; 2] = [ListTab::List, ListTab::Materials];

    fn label(self) -> &'static str {
        match self {
            ListTab::List => "List",
            ListTab::Materials => "Materials",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            ListTab::List => "The pieces to buy, by set or by power",
            ListTab::Materials => "The salvage and store currency the remaining pieces need",
        }
    }
}

/// The list's open state, held at the shell root for the containment reason every modal here
/// shares: a `fixed` backdrop is contained by the grid's `transform`ed surfaces (see
/// [`crate::modal`]).
#[derive(Clone, Copy)]
pub struct EnhancementListOpen(pub Signal<bool>);

/// Mounted by the shell above both layout roots. Renders nothing while closed.
#[component]
pub fn EnhancementListHost(database: Option<Db>) -> Element {
    let mut open = use_context::<EnhancementListOpen>().0;
    // Held here, above the body, so the order, tab and materials-line preference survive
    // closing and reopening; the last also survives a reload through localStorage.
    let order = use_signal(ListOrder::default);
    let tab = use_signal(ListTab::default);
    let mut show_routes = use_signal(|| true);
    let mut restored = use_signal(|| false);
    use_future(move || async move {
        if let Some(saved) = load_materials_per_piece().await {
            show_routes.set(saved);
        }
        restored.set(true);
    });
    use_effect(move || {
        let on = *show_routes.read();
        if !*restored.read() {
            return;
        }
        persist_materials_per_piece(on);
    });
    if !open() {
        return rsx! {};
    }
    rsx! {
        FloatingPanel {
            id: "enhancement-list",
            title: "Enhancement list".to_string(),
            default_size: (620.0, 680.0),
            on_close: move |_| open.set(false),
            EnhancementListBody { database, order, tab, show_routes }
        }
    }
}

#[component]
fn EnhancementListBody(
    database: Option<Db>,
    order: Signal<ListOrder>,
    tab: Signal<ListTab>,
    mut show_routes: Signal<bool>,
) -> Element {
    let session = use_context::<BuildSession>();
    let acquired = use_memo(move || session.build.read().enhancement_acquired.clone());
    // The material crosses, off the build like the piece ticks: an order is placed in the game
    // in its own sitting, whether or not the pieces that consume it are crafted yet.
    let bought = use_memo(move || session.build.read().enhancement_materials_acquired.clone());
    let mut copied = use_signal(|| Option::<Result<(), String>>::None);

    // Every hook runs before either early return below. A `use_memo` reached only on some
    // renders shifts the hook index of everything after it, and BOTH of those branches flip
    // during a session: the dataset resolves under an already-open modal, and clearing the
    // build empties a list that was full a moment ago.
    let loading = database.is_none();
    // A memo, not a signal: the list is a pure function of the build and the dataset, and
    // derived state that is STORED is state that can be stale.
    let power_database = database.clone();
    // The acquisition map, loaded when the list opens: the routes are read row by row, and
    // the startup bundle parse must not carry a map no build reads until it opens a shopping
    // list. Rows render without paths until it lands, the way prices render before they land.
    let dataset_database = database.clone();
    let dataset = use_memo(move || dataset_database.as_ref().and_then(|db| db.0.dataset_id()));
    let acquisition = use_resource(move || {
        let dataset = dataset();
        async move {
            match dataset {
                Some(id) => data_source::load_io_acquisition(id).await.ok(),
                None => None,
            }
        }
    });
    let acquisition_landed = move || -> Option<Arc<IoAcquisition>> {
        acquisition
            .read()
            .as_ref()
            .and_then(|loaded| loaded.clone())
    };
    let list = use_memo(move || match &database {
        Some(database) => {
            let acquisition = acquisition_landed();
            ShoppingList::build(&session.build.read(), &database.0, acquisition.as_deref())
        }
        None => ShoppingList::default(),
    });
    let by_power = use_memo(move || match (&power_database, order()) {
        (Some(database), ListOrder::ByPower) => {
            let acquisition = acquisition_landed();
            PowerList::build(&session.build.read(), &database.0, acquisition.as_deref())
        }
        _ => PowerList::default(),
    });
    // The view on screen: its sections, how many of each row are ticked, and whether its rows
    // name their set.
    let view = use_memo(move || match order() {
        ListOrder::BySet => {
            let list = list.read();
            (list.sections.clone(), list.shares(&acquired.read()), false)
        }
        ListOrder::ByPower => {
            let power = by_power.read();
            let shares = power.shares(&acquired.read(), &list.read());
            (power.sections.clone(), shares, true)
        }
    });
    let out = use_memo(move || list.read().outstanding(&acquired.read()));
    // What the build wants with nothing ticked off — the denominator of all three tallies, and
    // a whole walk of the list, so it is memoized rather than recomputed per tally per render.
    let full = use_memo(move || list.read().outstanding(&Acquired::new()));
    // The materials the remaining pieces ask for, totalled — the same arithmetic the copy's
    // Materials block runs, read off the same rows, so screen and paste cannot disagree.
    let materials =
        use_memo(move || material_totals(&list.read(), &acquired.read(), &bought.read()));

    // Prices. A memo between the list and the request so the request re-runs only when the
    // set of things to price changes, not on every tick or unrelated edit.
    let account = use_context::<Account>();
    let wanted = use_memo(move || list.read().auction_identifiers());
    let prices = use_resource(move || {
        let account = account.clone();
        let wanted = wanted();
        async move {
            if wanted.is_empty() {
                return Ok(None);
            }
            let cloud = account.prepared().await?;
            auction::fetch_prices(&cloud, &wanted).await.map(Some)
        }
    });
    let landed = move || -> Option<Prices> {
        prices
            .read()
            .as_ref()
            .and_then(|outcome| outcome.as_ref().ok())
            .cloned()
            .flatten()
    };
    let cost = use_memo(move || landed().map(|prices| list.read().cost(&acquired.read(), &prices)));

    if loading {
        return rsx! {
            div { class: "load-state", "Loading the dataset…" }
        };
    }
    if list.read().total_pieces == 0 {
        return rsx! {
            p { class: "enh-list__empty", "Nothing is slotted in this build yet." }
        };
    }
    // Read once for every row below rather than once per row.
    let shown_prices = landed();
    let (sections, shares, show_group) = view();
    let has_materials = !materials.read().is_empty();
    // No materials to show means no tab strip: the list is the only face.
    let active_tab = if has_materials { tab() } else { ListTab::List };

    rsx! {
        div { class: "enh-list",
            div { class: "enh-list__totals",
                Tally {
                    label: "Pieces",
                    remaining: out().pieces,
                    total: list.read().total_pieces,
                }
                Tally {
                    label: "Catalysts",
                    remaining: out().catalysts,
                    total: full().catalysts,
                }
                Tally {
                    label: "Boosters",
                    remaining: out().boosters,
                    total: full().boosters,
                }
                if !wanted.read().is_empty() {
                    div {
                        class: "enh-list__tally",
                        span { class: "enh-list__tally-label", "Influence" }
                        match (&*prices.read(), cost()) {
                            (Some(Err(_)), _) => rsx! {
                                span { class: "enh-list__tally-total", "unavailable" }
                            },
                            (Some(Ok(_)), Some(cost)) => rsx! {
                                span { class: "enh-list__tally-value",
                                    "{auction::format_influence(cost.remaining)}"
                                }
                                if cost.remaining != cost.total {
                                    span { class: "enh-list__tally-total",
                                        "/ {auction::format_influence(cost.total)}"
                                    }
                                }
                            },
                            _ => rsx! {
                                span { class: "enh-list__tally-total", "pricing…" }
                            },
                        }
                    }
                }
                div { class: "enh-list__actions",
                    button {
                        class: "seg",
                        r#type: "button",
                        disabled: acquired.read().is_empty() && bought.read().is_empty(),
                        onclick: move |_| {
                            session.commit(|build| {
                                build.enhancement_acquired.clear();
                                build.enhancement_materials_acquired.clear();
                            });
                            copied.set(None);
                        },
                        "Reset ticks"
                    }
                    button {
                        class: "seg is-primary",
                        r#type: "button",
                        onclick: move |_| async move {
                            let (sections, shares, with_group) = view();
                            let text = list.read().to_text(
                                &acquired.read(),
                                &bought.read(),
                                landed().as_ref(),
                                &sections,
                                &shares,
                                with_group,
                                show_routes(),
                            );
                            copied.set(Some(crate::clipboard::copy(&text).await));
                        },
                        "Copy the list"
                    }
                }
            }

            match copied() {
                Some(Ok(())) => rsx! {
                    p { class: "enh-list__status",
                        "Copied — the list and its materials are on your clipboard."
                    }
                },
                Some(Err(reason)) => rsx! {
                    p { class: "enh-list__status is-error",
                        "Nothing was copied: {reason}."
                    }
                },
                None => rsx! {},
            }

            if has_materials {
                div { class: "enh-list__tabs", role: "tablist", "aria-label": "Enhancement list views",
                    for option in ListTab::ALL {
                        button {
                            key: "{option.label()}",
                            class: if active_tab == option {
                                "enh-list__tab is-active"
                            } else {
                                "enh-list__tab"
                            },
                            r#type: "button",
                            role: "tab",
                            "aria-selected": active_tab == option,
                            title: "{option.hint()}",
                            onclick: move |_| {
                                tab.set(option);
                                copied.set(None);
                                // Each face opens at its top, not at the other face's scroll.
                                let _ = document::eval(
                                    "document.querySelector('.enh-list__body')?.scrollTo({ top: 0 });",
                                );
                            },
                            "{option.label()}"
                        }
                    }
                }
            }

            // One scroll region under the totals and tabs, for whichever face is open. A tall
            // Materials list gets its own tab instead of pushing the rows down the panel.
            div { class: "enh-list__body",
                if active_tab == ListTab::List {
                    div { class: "enh-list__pane",
                        div { class: "enh-list__order",
                            for option in ListOrder::ALL {
                                button {
                                    key: "{option.label()}",
                                    class: if order() == option { "seg active" } else { "seg" },
                                    r#type: "button",
                                    title: "{option.hint()}",
                                    "aria-pressed": order() == option,
                                    onclick: move |_| {
                                        order.set(option);
                                        copied.set(None);
                                    },
                                    "{option.label()}"
                                }
                            }
                            label {
                                class: "enh-list__option",
                                title: "Show each piece's Invention Table materials under its row, in the list and in the copy",
                                input {
                                    r#type: "checkbox",
                                    checked: show_routes(),
                                    onchange: move |evt: Event<FormData>| {
                                        show_routes.set(evt.checked());
                                        copied.set(None);
                                    },
                                }
                                span { "Materials per piece" }
                            }
                        }

                        p { class: "enh-list__hint",
                            "Click a row to mark one off; click it again to put it back. Ticks are "
                            "saved with the build, and both orders share them."
                        }

                        if let Some(Err(error)) = &*prices.read() {
                            p { class: "enh-list__status is-error",
                                "Auction prices could not be loaded: {error}."
                            }
                        }
                        if let Some(cost) = cost() {
                            p { class: "enh-list__hint",
                                "Influence is estimated from recent auction house sales."
                                if cost.unpriced == 1 {
                                    " 1 item with no recent sales is not counted."
                                } else if cost.unpriced > 1 {
                                    " {cost.unpriced} items with no recent sales are not counted."
                                }
                            }
                        }

                        for (index, (section, shares)) in sections.iter().zip(shares.iter()).enumerate() {
                            div { key: "{index}-{section.heading}", class: "enh-list__section",
                                h3 { class: "enh-list__heading", "{section.heading}" }
                                ul { class: "enh-list__rows",
                                    for (item, share) in section.items.iter().zip(shares.iter().copied()) {
                                        ItemRow {
                                            key: "{item.key}",
                                            item: item.clone(),
                                            acquired: share,
                                            show_group,
                                            show_routes: show_routes(),
                                            price: shown_prices.as_ref().and_then(|prices| item.price(prices)),
                                            on_tick: move |key: String| {
                                                session.commit(move |build| {
                                                    *build.enhancement_acquired.entry(key).or_insert(0) += 1;
                                                });
                                                copied.set(None);
                                            },
                                            on_clear: move |(key, share): (String, usize)| {
                                                let wanted = list.read().wanted(&key);
                                                session.commit(move |build| {
                                                    put_back(&mut build.enhancement_acquired, &key, share, wanted);
                                                });
                                                copied.set(None);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if active_tab == ListTab::Materials {
                    div { class: "enh-list__pane",
                        div { class: "enh-list__materials",
                            div { class: "enh-list__material-list",
                                for row in materials.read().iter() {
                                    MaterialChip {
                                        key: "{row.name}",
                                        row: row.clone(),
                                        on_cross: move |(name, done, count): (String, bool, i64)| {
                                            // An open row's count is what is still to order; crossing it
                                            // off orders all of it, so the stored count is the row's
                                            // need plus whatever was already ordered against it.
                                            let needed =
                                                count + bought.read().get(&name).map_or(0, |n| *n as i64);
                                            session.commit(move |build| {
                                                if done {
                                                    build.enhancement_materials_acquired.remove(&name);
                                                } else {
                                                    build
                                                        .enhancement_materials_acquired
                                                        .insert(name, needed as u32);
                                                }
                                            });
                                            copied.set(None);
                                        },
                                    }
                                }
                            }
                        }

                        p { class: "enh-list__hint",
                            "Click a material to cross off what you have ordered; click it again to "
                            "put it back. Crosses are saved with the build."
                        }
                    }
                }
            }
        }
    }
}

/// One `remaining / total` readout. The total is shown only once it differs from what is left,
/// so a fresh list reads as three plain numbers rather than three identical fractions.
#[component]
fn Tally(label: String, remaining: usize, total: usize) -> Element {
    rsx! {
        div { class: "enh-list__tally",
            span { class: "enh-list__tally-label", "{label}" }
            span { class: "enh-list__tally-value", "{remaining}" }
            if remaining != total {
                span { class: "enh-list__tally-total", "/ {total}" }
            }
        }
    }
}

/// One row. A `<button>` inside the `<li>` rather than a click handler on the row itself: this
/// is an action, and an action has to be reachable from the keyboard.
#[component]
fn ItemRow(
    item: Item,
    acquired: usize,
    /// Name the row's set beside the piece — the power view, whose headings are powers.
    show_group: bool,
    /// Whether the row prints its Invention Table route line beneath it (the reader's toggle).
    show_routes: bool,
    price: Option<RowPrice>,
    on_tick: EventHandler<String>,
    /// The row's key and how many copies it has ticked, to put back.
    on_clear: EventHandler<(String, usize)>,
) -> Element {
    let remaining = item.count - acquired;
    let done = remaining == 0;
    let key = item.key.clone();
    // What the dataset itself states for getting the piece, under the row and beside the
    // auction figure: the craft with materials and cost, a vendor with currency. Computed
    // here rather than in the rsx, and outside the button so the tick's accessible name
    // stays the row, not the recipe. A finished row draws nothing.
    let routes = if done || !show_routes {
        Vec::new()
    } else {
        route_lines(&item.acquisition)
    };

    rsx! {
        li { class: if done { "enh-list__row is-done" } else { "enh-list__row" },
            button {
                class: "enh-list__tick",
                r#type: "button",
                title: if done { "Put this row back on the list" } else { "Tick one off" },
                onclick: move |_| {
                    if done {
                        on_clear.call((key.clone(), acquired));
                    } else {
                        on_tick.call(key.clone());
                    }
                },
                span { class: "enh-list__count",
                    if done { "✓" } else { "{remaining}×" }
                }
                span { class: "enh-list__label",
                    if show_group {
                        span { class: "enh-list__group", "{item.group}" }
                    }
                    "{item.label}"
                }
                if !item.qualifiers.is_empty() {
                    span { class: "enh-list__qualifiers", "{item.qualifiers.join(\", \")}" }
                }
                if acquired > 0 && !done {
                    span { class: "enh-list__of", "of {item.count}" }
                }
                // The consumables are told apart by their own word, not by a colour: a stat hue
                // here would say "this is a stat" about a count of things you go and buy.
                if item.catalysts_each > 0 && !done {
                    span { class: "enh-list__need",
                        "{remaining * item.catalysts_each} catalyst"
                    }
                }
                if item.boosters_each > 0 && !done {
                    span { class: "enh-list__need",
                        "{remaining * item.boosters_each} boosters"
                    }
                }
                if !done {
                    match price {
                        Some(RowPrice::Each(each)) => rsx! {
                            span {
                                class: "enh-list__price",
                                title: "About {auction::format_influence(each)} each",
                                "{auction::format_influence(each * remaining as i64)}"
                            }
                        },
                        Some(RowPrice::NoSales) => rsx! {
                            span { class: "enh-list__price is-unsold", "no recent sales" }
                        },
                        None => rsx! {},
                    }
                }
                if item.set_unresolved {
                    span { class: "enh-list__unresolved", "set not in this dataset" }
                }
            }
            if !routes.is_empty() {
                div { class: "enh-list__routes",
                    for (index, route) in routes.iter().enumerate() {
                        span { key: "{index}", "{route}" }
                    }
                }
            }
        }
    }
}

/// One material chip: what is still to order — or what was ordered, crossed off — and the
/// click that crosses it off or puts it back. A `<button>` for the reason the piece rows are:
/// a cross-off is an action, and an action has to be reachable from the keyboard.
#[component]
fn MaterialChip(row: MaterialRow, on_cross: EventHandler<(String, bool, i64)>) -> Element {
    let MaterialRow {
        name,
        count,
        currency,
        done,
    } = row;
    // The handler's own copy: the children below read these, and a handler that moved them
    // would take the words out of the button.
    let clicked = (name.clone(), done, count);
    rsx! {
        button {
            class: if done { "enh-list__material is-done" } else { "enh-list__material" },
            r#type: "button",
            title: if done {
                "Ordered — click to put it back on the list"
            } else {
                "Click to cross it off once you have ordered it"
            },
            "aria-pressed": done,
            // The handler is called more than once, so it clones its own copy each time —
            // the same rule the piece rows' tick follows.
            onclick: move |_| on_cross.call((clicked.0.clone(), clicked.1, clicked.2)),
            if done {
                span { class: "enh-list__material-check", "✓" }
            }
            span { class: "enh-list__material-count", "{count}" }
            span { class: "enh-list__material-name", "{name}" }
            if currency {
                span { class: "enh-list__material-kind", "store" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coh_data::skif;
    use std::path::PathBuf;

    fn homecoming() -> PowerDatabase {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/homecoming/bundle.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads")
    }

    /// One piece of every kind, as a file hands them over: display names blank.
    const FILE: &str = r#"{
      "version": 5,
      "build": {
        "dataset": "homecoming",
        "archetype": "tanker",
        "level": 50,
        "primary": {
          "id": "tanker/stone-armor",
          "powers": [{
            "internalName": "Granite_Armor",
            "level": 26,
            "slots": [
              { "type": "io-set", "setId": "absolute_amazement", "pieceNum": 1, "level": 50, "booster": 2 },
              { "type": "io-generic", "stat": "Defense", "level": 50 },
              { "type": "special", "category": "hamidon", "id": "endoplasm" },
              { "type": "origin", "stat": "Defense", "tier": "SO", "relativeLevel": 1 }
            ]
          }]
        },
        "secondary": { "id": "tanker/super-strength" }
      }
    }"#;

    fn keys(build: &CharacterState, database: &PowerDatabase) -> Vec<String> {
        ShoppingList::build(build, database, None)
            .items()
            .map(|item| item.key.clone())
            .collect()
    }

    /// A tick saved on a build picked in this session has to find its row once the build is
    /// reopened from a file, where every display name comes back blank.
    #[test]
    fn a_tick_finds_its_row_after_a_save_and_reopen() {
        let database = homecoming();
        let from_file = skif::decode(FILE, &database).expect("decodes").build;
        let mut picked = from_file.clone();
        for power in picked.primary.powers.iter_mut() {
            for piece in power.slots.iter_mut().flatten() {
                piece.name = format!("{} (picker name)", piece.id);
                if let EnhancementKind::IoSet { set_name, .. } = &mut piece.kind {
                    *set_name = "Absolute Amazement".to_string();
                }
            }
        }
        let before = keys(&picked, &database);
        assert_eq!(before.len(), 4, "one row per kind: {before:?}");

        let text = skif::encode(&picked, &database).expect("encodes");
        let reopened = skif::decode(&text, &database).expect("decodes").build;
        assert_eq!(keys(&reopened, &database), before);
    }

    /// A set's heading names its category too, since that's how the auction house files it —
    /// even on a reopened build, whose set names come back blank.
    #[test]
    fn a_set_heading_names_its_category() {
        let database = homecoming();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, None);
        assert_eq!(list.sections[0].heading, "Absolute Amazement - Stuns");
    }

    /// The acquisition map as it ships, read from the committed contract — the same bytes the
    /// app embeds and fetches.
    fn acquisition() -> IoAcquisition {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/homecoming/io-acquisition.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        coh_data::io_acquisition::io_acquisition(&bytes).expect("map loads")
    }

    /// One piece of every kind, and what the dataset itself states for it: the set piece's
    /// level-50 invention craft with its materials and cost, the common's template craft at
    /// its level, and none for the special and the origin — pieces no lookup names a recipe
    /// for, which say so honestly rather than borrowing a neighbour's.
    #[test]
    fn a_row_states_the_routes_the_dataset_lists_for_its_piece() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));

        let piece = list
            .items()
            .find(|item| item.group.starts_with("Absolute Amazement"))
            .expect("the set piece");
        assert_eq!(piece.acquisition.len(), 1, "{:?}", piece.acquisition);
        let craft = &piece.acquisition[0];
        assert_eq!(craft.level, 50);
        assert_eq!(craft.workshops, ["Worktable_Invention"]);
        assert!(craft
            .ingredients
            .contains(&("S_PsionicThreatReport".to_string(), 1)));
        assert!(craft.cost.contains(&"600000".to_string()));

        // The common joins through its template and reads the step at or below its level.
        let common = list
            .items()
            .find(|item| item.group == "Generic IOs")
            .expect("the common");
        assert!(!common.acquisition.is_empty());
        assert!(common
            .acquisition
            .iter()
            .all(|route| route.level == 50 && !route.ingredients.is_empty()));
        assert!(common
            .acquisition
            .iter()
            .any(|route| route.ingredients.contains(&("S_Fortune".to_string(), 1))));

        let special = list
            .items()
            .find(|item| item.key.starts_with("special:"))
            .expect("the special");
        assert!(
            special.acquisition.is_empty(),
            "no Hamidon recipe is stated"
        );

        let origin = list
            .items()
            .find(|item| item.group == "SO Enhancements")
            .expect("the origin");
        assert!(
            origin.acquisition.is_empty(),
            "no lookup names an origin piece"
        );
    }

    /// An attuned piece carries no craft level to read: it gets the level-1 rows the dataset
    /// states for it — the alt-table attunement row and the vendor row where one is stated —
    /// and reads past the per-level empty repeats a handful of records carry (the Overwhelming
    /// Force record states 43 routes; the level-1 read is the piece, not the artifact).
    #[test]
    fn an_attuned_piece_reads_its_level_one_routes() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "io-set", "setId": "overwhelming_force", "pieceNum": 1, "attuned": true },
                  { "type": "io-set", "setId": "absolute_amazement", "pieceNum": 1, "attuned": true }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));

        let force = list
            .items()
            .find(|item| item.key.contains("set:overwhelming_force:1"))
            .expect("the Overwhelming Force piece");
        assert_eq!(force.acquisition.len(), 2, "{:?}", force.acquisition);
        assert!(force.acquisition.iter().all(|route| route.level == 1));
        let alt = force
            .acquisition
            .iter()
            .find(|route| route.workshops == ["Worktable_Alt"])
            .expect("the attunement row");
        assert!(alt.ingredients.is_empty() && alt.cost.is_empty());
        let vendor = force
            .acquisition
            .iter()
            .find(|route| route.workshops == ["Worktable_Merit"])
            .expect("the vendor row the dataset states");
        assert!(vendor
            .ingredients
            .contains(&("S_MeritReward".to_string(), 100)));

        // A piece whose record states no vendor row gets the attunement row alone.
        let amazement = list
            .items()
            .find(|item| item.key.contains("set:absolute_amazement:1"))
            .expect("the attuned Amazement piece");
        assert_eq!(
            amazement.acquisition.len(),
            1,
            "{:?}",
            amazement.acquisition
        );
        assert_eq!(amazement.acquisition[0].workshops, ["Worktable_Alt"]);
        assert!(amazement.acquisition[0].ingredients.is_empty());
    }

    /// A piece with no stored level defers to the build's, and the planner's clamps bring it
    /// into the set's band: an Achilles' Heel piece on a level-50 build reads the level-20
    /// craft — the level the game actually has it at, the set topping out at 20 — through the
    /// same [`craft_level_for`] the re-level tool decides by.
    #[test]
    fn a_deferred_level_reads_the_recipe_the_clamps_land_on() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "io-set", "setId": "achilles_heel", "pieceNum": 1 }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let item = list.items().next().expect("one row");
        assert_eq!(item.acquisition.len(), 1, "{:?}", item.acquisition);
        let craft = &item.acquisition[0];
        assert_eq!(craft.level, 20);
        assert_eq!(craft.workshops, ["Worktable_Invention"]);
        assert!(craft
            .ingredients
            .contains(&("S_RuneboundArmor".to_string(), 1)));
        assert!(craft.cost.contains(&"34500".to_string()));
    }

    /// A common IO defers to the build's level and lands on a roster step: a level-47 build's
    /// Run Speed IO is the level-45 craft, because a common exists only at the roster's own
    /// levels — the BOOST-6 step the picker follows, read here rather than restated.
    #[test]
    fn a_common_defers_to_a_roster_step() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 47,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "io-generic", "stat": "Run Speed" }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let item = list.items().next().expect("one row");
        assert!(!item.acquisition.is_empty());
        assert!(item
            .acquisition
            .iter()
            .all(|route| route.level == 45 && route.workshops == ["Worktable_Invention"]));
        assert!(item.acquisition[0]
            .ingredients
            .contains(&("S_NevermeltingIce".to_string(), 1)));
    }

    /// The route line as the surface reads it: the workshop, the materials by name, the cost
    /// in influence — a vendor's currency is its ingredient, and an attunement row that
    /// states neither draws nothing, the row's own catalyst count telling that story. Two
    /// recipes that read alike are one line.
    #[test]
    fn a_route_reads_as_workshop_materials_and_cost() {
        let craft = IoRoute {
            level: 20,
            level_min: 0,
            level_max: 0,
            workshops: vec!["Worktable_Invention".to_string()],
            ingredients: vec![
                ("S_RuneboundArmor".to_string(), 1),
                ("S_Polycarbon".to_string(), 1),
            ],
            cost: vec!["34500".to_string()],
        };
        assert_eq!(
            route_line(&craft).as_deref(),
            Some("Invention Table — Runebound Armor 1, Polycarbon 1 — 35K influence")
        );

        let vendor = IoRoute {
            level: 1,
            level_min: 10,
            level_max: 50,
            workshops: vec!["Worktable_Merit".to_string()],
            ingredients: vec![("S_MeritReward".to_string(), 100)],
            cost: vec![],
        };
        assert_eq!(
            route_line(&vendor).as_deref(),
            Some("Merit store — Merit Reward 100")
        );

        let attunement = IoRoute {
            level: 1,
            level_min: 0,
            level_max: 0,
            workshops: vec!["Worktable_Alt".to_string()],
            ingredients: vec![],
            cost: vec![],
        };
        assert_eq!(route_line(&attunement), None);

        let lines = route_lines(&[craft.clone(), craft.clone(), vendor]);
        assert_eq!(
            lines.len(),
            2,
            "a recipe that reads alike is one line: {lines:?}"
        );
    }

    /// The total of what the remaining pieces ask for: each crafted piece's one salvage set —
    /// the Defense common states two level-50 recipe rows with the same salvage at two costs
    /// and counts once — the set piece's own craft, nothing from the special or the origin,
    /// and no currency unless a record states a vendor row. The order is the shopping trip's:
    /// count descending, then name ascending, within each kind.
    #[test]
    fn the_materials_total_once_per_remaining_copy() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let totals = material_totals(&list, &Acquired::new(), &Acquired::new());

        let row = |name: &str| totals.iter().find(|row| row.name == name);
        assert_eq!(row("Psionic Threat Report").map(|row| row.count), Some(1));
        assert_eq!(row("Fortune").map(|row| row.count), Some(1));
        assert!(
            row("Merit Reward").is_none(),
            "no record in this build states a vendor row"
        );
        for window in totals.windows(2) {
            let (a, b) = (&window[0], &window[1]);
            if a.currency != b.currency {
                continue;
            }
            assert!(
                b.count < a.count || (b.count == a.count && a.name <= b.name),
                "unordered materials: {a:?} then {b:?}"
            );
        }
    }

    /// An attuned piece contributes only the vendor currency its record states — the
    /// Overwhelming Force record's level-1 vendor row — and its attunement row, which states
    /// no materials, contributes nothing beside it.
    #[test]
    fn an_attuned_piece_contributes_its_vendor_currency() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "io-set", "setId": "overwhelming_force", "pieceNum": 1, "attuned": true }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        assert_eq!(
            material_totals(&list, &Acquired::new(), &Acquired::new()),
            vec![MaterialRow {
                name: "Merit Reward".to_string(),
                count: 100,
                currency: true,
                done: false,
            }]
        );
    }

    /// Ticking a row takes its salvage out of the totals: the aggregate reads off the
    /// remaining copies, the list's own arithmetic.
    #[test]
    fn a_tick_drops_its_salvage_from_the_totals() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let key = list
            .items()
            .find(|item| item.key.contains("set:absolute_amazement:1"))
            .expect("the set piece")
            .key
            .clone();
        let mut acquired = Acquired::new();
        acquired.insert(key, 1);
        let totals = material_totals(&list, &acquired, &Acquired::new());
        assert!(
            totals.iter().all(|row| row.name != "Psionic Threat Report"),
            "the ticked piece's salvage is still in the totals: {totals:?}"
        );
        assert_eq!(
            totals
                .iter()
                .find(|row| row.name == "Fortune")
                .map(|row| row.count),
            Some(1),
            "the unticked piece's salvage is gone"
        );
    }

    /// Currency accumulates across the copies of a row: two attuned pieces of the same
    /// configuration are one row two deep, and the vendor currency totals for both.
    #[test]
    fn the_currency_totals_accumulate_across_copies() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "io-set", "setId": "overwhelming_force", "pieceNum": 1, "attuned": true },
                  { "type": "io-set", "setId": "overwhelming_force", "pieceNum": 1, "attuned": true }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        assert_eq!(
            material_totals(&list, &Acquired::new(), &Acquired::new()),
            vec![MaterialRow {
                name: "Merit Reward".to_string(),
                count: 200,
                currency: true,
                done: false,
            }]
        );
    }

    /// A build whose pieces state no recipe states no block: the copy carries rows and
    /// nothing else, rather than an empty Materials heading.
    #[test]
    fn the_copy_drops_the_materials_block_when_nothing_is_stated() {
        let database = homecoming();
        let map = acquisition();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "origin", "stat": "Defense", "tier": "SO", "relativeLevel": 1 }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let acquired = Acquired::new();
        let sections = list.sections.clone();
        let shares = list.shares(&acquired);
        let text = list.to_text(
            &acquired,
            &Acquired::new(),
            None,
            &sections,
            &shares,
            false,
            true,
        );
        assert!(
            !text.contains("Materials"),
            "a build stating no recipe still grew a block: {text}"
        );
    }

    /// The copy carries the Materials block after the rows: one paste is the whole shopping
    /// trip, pieces and materials alike.
    #[test]
    fn the_copy_carries_the_materials_block() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let acquired = Acquired::new();
        let sections = list.sections.clone();
        let shares = list.shares(&acquired);
        let text = list.to_text(
            &acquired,
            &Acquired::new(),
            None,
            &sections,
            &shares,
            false,
            true,
        );
        let at = text
            .find("Materials")
            .expect("the Materials block in the copy");
        assert!(text[at..].contains("1 Psionic Threat Report"));
        assert!(text[at..].contains("1 Fortune"));
    }

    /// The materials-per-piece toggle: off, the copy drops the per-piece Invention Table lines
    /// while the Materials block still totals them; on, the lines are there.
    #[test]
    fn the_copy_can_omit_the_per_piece_routes() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let acquired = Acquired::new();
        let sections = list.sections.clone();
        let shares = list.shares(&acquired);
        let with = list.to_text(
            &acquired,
            &Acquired::new(),
            None,
            &sections,
            &shares,
            false,
            true,
        );
        let without = list.to_text(
            &acquired,
            &Acquired::new(),
            None,
            &sections,
            &shares,
            false,
            false,
        );
        assert!(with.contains("Invention Table —"), "{with}");
        assert!(!without.contains("Invention Table"), "{without}");
        assert!(without.contains("Materials"), "{without}");
    }

    fn row(estimate: Option<i64>) -> Option<PriceRow> {
        Some(PriceRow {
            raw_identifier: String::new(),
            avg_price: estimate,
            min_price: None,
            max_price: None,
            sample_count: None,
            last_sale_at: None,
            fetched_at: String::new(),
            not_found: estimate.is_none(),
        })
    }

    /// The set piece and the special are priced under the keys the export names them by, the
    /// common and the origin are not priced at all, and the booster the +2 implies is asked for
    /// alongside them.
    #[test]
    fn a_homecoming_build_asks_for_its_set_pieces_specials_and_materials() {
        let database = homecoming();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, None);
        assert!(list.priced);

        let priced: Vec<String> = list.items().filter_map(|i| i.auction_id.clone()).collect();
        assert_eq!(priced.len(), 2, "the set piece and the special: {priced:?}");
        assert!(
            priced[0].starts_with("5 Boosts.") && priced[0].ends_with(" 49"),
            "{priced:?}"
        );
        assert_eq!(
            priced[1],
            "5 Boosts.Hamidon_Accuracy_Mez.Hamidon_Accuracy_Mez 49"
        );

        let mut wanted = priced;
        wanted.push(auction::BOOSTER_IDENTIFIER.to_string());
        assert_eq!(list.auction_identifiers(), wanted);
    }

    /// The bug report: two D-Sync Conduits at +3 on a level-50 build are level-53 pieces, priced
    /// as such, and ticking them off takes their price out of what is left to spend.
    #[test]
    fn a_special_is_priced_at_its_absolute_level_and_follows_the_ticks() {
        let database = homecoming();
        let file = r#"{
          "version": 5,
          "build": {
            "dataset": "homecoming",
            "archetype": "tanker",
            "level": 50,
            "primary": {
              "id": "tanker/stone-armor",
              "powers": [{
                "internalName": "Granite_Armor",
                "level": 26,
                "slots": [
                  { "type": "special", "category": "d-sync", "id": "conduit", "relativeLevel": 3 },
                  { "type": "special", "category": "d-sync", "id": "conduit", "relativeLevel": 3 }
                ]
              }]
            },
            "secondary": { "id": "tanker/super-strength" }
          }
        }"#;
        let build = skif::decode(file, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, None);
        let item = list.items().next().expect("one row").clone();
        assert_eq!(item.count, 2);
        let id = item.auction_id.clone().expect("the conduit is priced");
        assert_eq!(
            id,
            "5 Boosts.DSync_Endurance_Modification_Recharge.DSync_Endurance_Modification_Recharge 52"
        );

        let prices: Prices = [(id, row(Some(100_000_000)))].into_iter().collect();
        assert_eq!(list.cost(&Acquired::new(), &prices).remaining, 200_000_000);
        let ticked: Acquired = [(item.key, 2)].into_iter().collect();
        let after = list.cost(&ticked, &prices);
        assert_eq!((after.remaining, after.total), (0, 200_000_000));
    }

    /// A tick moves a row's share out of what is left without repricing it, and a piece with no
    /// sales is counted beside the total instead of as zero inside it.
    #[test]
    fn the_cost_follows_the_ticks_and_names_what_it_left_out() {
        let database = homecoming();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, None);
        let piece = list.items().find_map(|i| i.auction_id.clone()).unwrap();
        let key = list
            .items()
            .find(|i| i.auction_id.is_some())
            .unwrap()
            .key
            .clone();

        let special = list
            .items()
            .filter_map(|i| i.auction_id.clone())
            .nth(1)
            .unwrap();
        let mut prices: Prices = HashMap::new();
        prices.insert(piece.clone(), row(Some(1_000_000)));
        prices.insert(special, row(Some(10_000_000)));
        prices.insert(auction::BOOSTER_IDENTIFIER.to_string(), row(Some(100_000)));

        let fresh = list.cost(&Acquired::new(), &prices);
        assert_eq!(
            fresh,
            Cost {
                remaining: 11_200_000,
                total: 11_200_000,
                unpriced: 0
            }
        );

        let ticked: Acquired = [(key, 1)].into_iter().collect();
        let after = list.cost(&ticked, &prices);
        assert_eq!(
            after,
            Cost {
                remaining: 10_000_000,
                total: 11_200_000,
                unpriced: 0
            }
        );

        prices.insert(piece, row(None));
        let unsold = list.cost(&Acquired::new(), &prices);
        assert_eq!(
            unsold,
            Cost {
                remaining: 10_200_000,
                total: 10_200_000,
                unpriced: 1
            }
        );
    }
    /// Two powers, taken out of bucket order, both wanting the same common IO.
    const TWO_POWERS: &str = r#"{
      "version": 5,
      "build": {
        "dataset": "homecoming",
        "archetype": "tanker",
        "level": 50,
        "primary": {
          "id": "tanker/stone-armor",
          "powers": [
            {
              "internalName": "Granite_Armor",
              "level": 26,
              "slots": [
                { "type": "io-generic", "stat": "Defense", "level": 50 },
                { "type": "io-set", "setId": "absolute_amazement", "pieceNum": 1, "level": 50 }
              ]
            },
            {
              "internalName": "Stone_Skin",
              "level": 1,
              "slots": [
                { "type": "io-generic", "stat": "Defense", "level": 50 },
                { "type": "io-generic", "stat": "Defense", "level": 50 }
              ]
            }
          ]
        },
        "secondary": { "id": "tanker/super-strength" }
      }
    }"#;

    /// The power view lists powers by the level they are taken at, names the set on each row,
    /// and hands a shared purchase's ticks to the earliest power first.
    #[test]
    fn the_power_view_reads_in_level_order_and_shares_the_ticks() {
        let database = homecoming();
        let build = skif::decode(TWO_POWERS, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, None);
        let powers = PowerList::build(&build, &database, None);

        let headings: Vec<&str> = powers.sections.iter().map(|s| s.heading.as_str()).collect();
        assert_eq!(headings.len(), 2, "{headings:?}");
        assert!(headings[0].starts_with("Level 1 · "), "{headings:?}");
        assert!(headings[1].starts_with("Level 26 · "), "{headings:?}");

        let generic = list
            .items()
            .find(|item| item.group == "Generic IOs")
            .expect("the common IO")
            .clone();
        assert_eq!(generic.count, 3, "one purchase row across both powers");

        // Two of the three bought: both go to the level-1 power.
        let mut acquired: Acquired = [(generic.key.clone(), 2)].into_iter().collect();
        let shares = powers.shares(&acquired, &list);
        assert_eq!(shares[0], vec![2]);
        assert_eq!(shares[1].iter().sum::<usize>(), 0);

        // Putting the level-1 row back takes its two off and leaves nothing behind.
        put_back(&mut acquired, &generic.key, 2, list.wanted(&generic.key));
        assert!(acquired.is_empty());

        // A count stored past what the build wants is capped before a by-set clear, so the
        // row really does come back.
        let mut over: Acquired = [(generic.key.clone(), 9)].into_iter().collect();
        put_back(&mut over, &generic.key, 3, 3);
        assert!(over.is_empty());
    }

    /// Crossing a material off is the owner's own act — the order is placed in the game, the
    /// row clicked — and it marks the row done, shows what was ordered, and sorts it after the
    /// open rows. The cross is keyed by the name the block shows.
    #[test]
    fn crossing_off_a_material_marks_it_done_and_puts_it_last() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let mut bought = Acquired::new();
        bought.insert("Fortune".to_string(), 1);
        let totals = material_totals(&list, &Acquired::new(), &bought);
        let crossed = totals
            .iter()
            .find(|row| row.name == "Fortune")
            .expect("the row");
        assert!(crossed.done);
        assert_eq!(crossed.count, 1, "a crossed-off row shows what was ordered");
        assert_eq!(
            totals.last().map(|row| row.name.as_str()),
            Some("Fortune"),
            "the crossed-off row sorts last: {totals:?}"
        );
        assert!(
            totals[..totals.len() - 1].iter().all(|row| !row.done),
            "another row crossed itself: {totals:?}"
        );
    }

    /// An order placed ahead of the need survives the need shrinking, the way an over-ticked
    /// piece does: the row stays crossed off and shows what the build still asks for.
    #[test]
    fn an_over_ordered_material_survives_the_need_shrinking() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let mut bought = Acquired::new();
        bought.insert("Fortune".to_string(), 9);
        let totals = material_totals(&list, &Acquired::new(), &bought);
        let crossed = totals
            .iter()
            .find(|row| row.name == "Fortune")
            .expect("the row");
        assert!(crossed.done);
        assert_eq!(
            crossed.count, 1,
            "the row shows the need, not the over-order"
        );
    }

    /// The cross is the owner's record of an order placed in the game, so a piece's tick does
    /// not undo it: tick the piece whose craft asked for the material and the row leaves the
    /// totals, nothing left to order; untick and it returns still crossed off.
    #[test]
    fn a_cross_survives_its_piece_s_tick_and_comes_back_with_it() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let mut bought = Acquired::new();
        bought.insert("Fortune".to_string(), 1);
        let key = list
            .items()
            .find(|item| item.key.starts_with("generic:Defense"))
            .expect("the Defense common")
            .key
            .clone();
        let mut acquired = Acquired::new();
        acquired.insert(key, 1);
        let gone = material_totals(&list, &acquired, &bought);
        assert!(
            gone.iter().all(|row| row.name != "Fortune"),
            "the ticked piece's common still asks for Fortune: {gone:?}"
        );
        let back = material_totals(&list, &Acquired::new(), &bought);
        let crossed = back
            .iter()
            .find(|row| row.name == "Fortune")
            .expect("the row returns");
        assert!(
            crossed.done,
            "the unticked row came back open, though the order was placed"
        );
    }

    /// The copy carries the crosses: an ordered material reads `x <count> <name>`, so the paste
    /// says what is still to get as well as what the build asked for.
    #[test]
    fn the_copy_marks_crossed_off_materials() {
        let database = homecoming();
        let map = acquisition();
        let build = skif::decode(FILE, &database).expect("decodes").build;
        let list = ShoppingList::build(&build, &database, Some(&map));
        let acquired = Acquired::new();
        let mut bought = Acquired::new();
        bought.insert("Fortune".to_string(), 1);
        let sections = list.sections.clone();
        let shares = list.shares(&acquired);
        let text = list.to_text(&acquired, &bought, None, &sections, &shares, false, true);
        let at = text.find("Materials").expect("the Materials block");
        let block = &text[at..];
        assert!(
            block.contains("x 1 Fortune"),
            "the cross is missing: {block}"
        );
        assert!(
            block.contains("1 Psionic Threat Report"),
            "an open row went missing: {block}"
        );
        assert!(
            !block.contains("x 1 Psionic"),
            "an open row grew a cross: {block}"
        );
    }
}
