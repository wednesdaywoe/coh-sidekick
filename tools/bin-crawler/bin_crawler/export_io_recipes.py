"""Export the IO-acquisition recipes (baserecipes.bin) as JSON.

Scope: every DetailRecipe that produces an enhancement — `creates_enhancement`
set, or an `enhancement_reward` naming one — which is the invention-table craft
(salvage and a cost, one IO out) plus the stores that hand IOs over for a
currency (merit, tickets, astral/PvP merit, influence). The scope rule is the
record's own flags, never an English workshop name: `Worktable_Invention` and
`Worktable_Alt` say craft, the store workshops say buy, and the view reads the
workshops it is given.

**One shape across the forks.** The reward slot that carries the IO differs by
record layout: homecoming and brainstorm carry the invention craft in
`invent_reward` (a `Boosts.<Set>.<Set>` link) and the stores in
`enhancement_reward`; rebirth and thunderspy carry both in `enhancement_reward`.
So each record is normalised to the IO it produces: `io` is the link's last
segment or the bare reward name, `io_link` keeps the raw link for provenance,
and `reward_slot` says which field carried it. The join a planner surface makes
is on `io`; the build's slots carry the same names.

Fields kept are the ones an acquisition path is made of: the IO, its level and
rarity, the workshops, the ingredients as the recipes state them (`salvage`,
amounts included — for a craft these are the materials, for a store the
currency), the creation cost and the vendor prices. Display strings are left
out: the list names an IO from the set catalog and an ingredient from the
salvage catalog, so resolving them here would bloat the export for nothing.

All three forks ship baserecipes.bin, so this export is dataset-namespaced like
the powers tree: homecoming writes `exported_powers/io-acquisition-recipes.json.gz`,
the forks write `exported_powers/<dataset>/io-acquisition-recipes.json.gz`.
Gzipped with mtime=0: the raw catalog is 13 MB a dataset and the bytes must be
identical run to run, since the manifest's digest and the regen diff are over
bytes. Each output dir is stamped with `io_recipes_export_manifest.json` for
the export-staleness guard.

Usage:
  python3 -m bin_crawler.export_io_recipes --source homecoming
  python3 -m bin_crawler.export_io_recipes --source rebirth
  python3 -m bin_crawler.export_io_recipes --source thunderspy
"""
import argparse
import gzip
import json
from pathlib import Path

from bin_crawler.assets_dir import BinResolver, add_source_arguments, resolve_export_source
from bin_crawler.assets_sources import dataset_for_path
from bin_crawler.parser._recipes import parse_recipes
from bin_crawler._export_fingerprint import io_recipes_fingerprint
from bin_crawler._export_digest import ExportTree


def _in_scope(rec) -> bool:
    """Produces an enhancement: the craft flag set, or a reward naming one."""
    return bool(rec.creates_enhancement) or bool(rec.enhancement_reward)


def _io_name(link: str) -> str:
    """The IO a reward link names: its last segment. `Boosts.Crafted_Damage.Crafted_Damage`
    is the Crafted_Damage IO; a bare `Bonesnap_A` is itself."""
    return link.rsplit('.', 1)[-1] if link else ''


def _normalise(rec) -> dict:
    if rec.enhancement_reward:
        slot, raw = 'enhancement_reward', rec.enhancement_reward
    else:
        slot, raw = 'invent_reward', rec.invent_reward
    return {
        'io': _io_name(raw),
        'io_link': raw,
        'reward_slot': slot,
        'level': rec.level,
        'level_min': rec.level_min,
        'level_max': rec.level_max,
        'rarity': rec.rarity,
        'workshops': list(rec.workshops),
        'ingredients': [[c.name, c.amount] for c in rec.salvage],
        'creation_cost': list(rec.creation_cost),
        'buy_from_vendor': rec.buy_from_vendor,
        'sell_to_vendor': rec.sell_to_vendor,
    }


def _default_output(assets_dir: str) -> Path:
    known = dataset_for_path(assets_dir)
    if known is None:
        raise SystemExit(
            f"{assets_dir} is not a registered dataset ring — pass --output "
            f"explicitly for an unregistered tree")
    dataset, _ring = known
    base = Path("./exported_powers")
    if dataset != "homecoming":
        base = base / dataset
    return base / "io-acquisition-recipes.json.gz"


def main():
    ap = argparse.ArgumentParser(
        description="Export IO-acquisition recipes (craft and store) as JSON")
    add_source_arguments(ap)
    ap.add_argument("--output", default=None,
                    help="Output JSON path (default: per-dataset under "
                         "./exported_powers)")
    args = ap.parse_args()

    assets_dir = resolve_export_source(args)
    out_file = Path(args.output) if args.output else _default_output(assets_dir)
    out_file.parent.mkdir(parents=True, exist_ok=True)

    resolver = BinResolver(assets_dir)
    print(f"Source: {resolver.source_description}", flush=True)
    if not resolver.has("baserecipes.bin"):
        raise SystemExit("baserecipes.bin not found — nothing to export.")

    records = parse_recipes(resolver.read("baserecipes.bin"))
    scoped = [r for r in records if _in_scope(r)]
    n_craft = sum(1 for r in scoped if r.creates_enhancement)
    print(f"Parsed {len(records)} recipes; in scope {len(scoped)} "
          f"({n_craft} flagged as creating an enhancement).")

    out_records = [_normalise(r) for r in scoped]
    missing = [r['io_link'] for r in out_records if not r['io']]
    if missing:
        raise SystemExit(f"{len(missing)} in-scope recipes name no IO, e.g. "
                         f"{missing[:3]} — the scope rule is wrong.")

    # Gzipped, and deterministically so: the raw catalog runs 13 MB a dataset
    # across four datasets, and the repo's exports stay small enough to commit.
    # mtime=0 keeps the bytes identical run to run — the manifest's digest and
    # the regen diff are both over bytes, so a timestamped gzip would dirty
    # the tree on every re-export.
    payload = gzip.compress(json.dumps({"recipes": out_records}, indent=1).encode('utf-8'),
                            mtime=0)
    tree = ExportTree(out_file.parent)
    tree.write_bytes(out_file, payload)
    print(f"Wrote {out_file} ({len(out_records)} records, "
          f"{len(payload) / 1024 / 1024:.1f} MB gz)")

    manifest = {
        "schema": "bin-crawler-export-manifest/3",
        "io_recipes_fingerprint": io_recipes_fingerprint(),
        "source": resolver.provenance(),
        "content_digest": tree.digest(),
        "file_count": tree.file_count,
        "io_recipes_records": len(out_records),
    }
    manifest_file = out_file.parent / "io_recipes_export_manifest.json"
    tree.write_manifest(manifest_file, manifest)
    print(f"Stamped {manifest_file}")


if __name__ == "__main__":
    main()