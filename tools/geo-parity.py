"""Checks coh_costume's .geo reader against CoH-Blender-Tools' Python reader, mesh by mesh.

For every player_library/*.geo in each folder of .pigg bundles, both sides print one line per
mesh: its name, point and triangle counts, sha256 of each array (as little-endian f32 / u32)
and its texture runs. Any difference is printed and the exit status is 1.

    python3 tools/geo-parity.py <assets/live> <assets/issue24> [--blender-tools ~/Github/CoH-Blender-Tools]

The Python reader sums position deltas in 64-bit floats; the game (and Rust) sum in 32-bit.
Python's positions are re-summed in 32 bits before hashing, and every mesh where that changes
anything is printed, so the difference is visible rather than absorbed.
"""

import argparse
import hashlib
import os
import struct
import subprocess
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools" / "pigg-wrangler"))

from pigg_wrangler.pigg import PiggArchive  # noqa: E402


def digest(fmt: str, values) -> str:
    return hashlib.sha256(b"".join(struct.pack(fmt, v) for v in values)).hexdigest()


def to_f32(value: float) -> float:
    return struct.unpack("<f", struct.pack("<f", value))[0]


def summed_in_f32(points):
    """The Python reader's points re-summed in 32 bits, as the game sums them. Its 64-bit
    deltas are exact (each a multiple of a power of two), so only the running sum changes."""
    previous = [0.0] * 3
    total = [0.0] * 3
    out = []
    for point in points:
        for axis in range(3):
            step = point[axis] - previous[axis]
            previous[axis] = point[axis]
            total[axis] = to_f32(total[axis] + to_f32(step))
        out.append(tuple(total))
    return out


def hash_file(job):
    bundle_path, entry_path, tools = job
    sys.path.insert(0, tools)
    from io_coh_anim.formats.geo import _parse_geo

    name = Path(bundle_path).name
    data = PiggArchive(bundle_path).extract(entry_path)
    try:
        geo = _parse_geo(data)
    except (
        Exception
    ) as error:  # the reference failing is a line to compare, not a crash
        return [f"{name}\t{entry_path}\tERROR\t{error}"]
    lines = []
    for index, m in enumerate(geo.models):
        plain = digest("<f", (c for v in m.vertices for c in v))
        if plain != digest("<f", (c for v in summed_in_f32(m.vertices) for c in v)):
            print(f"32-bit sums differ from 64-bit: {entry_path} mesh {index} {m.name}")
        runs = ",".join(f"{geo.tex_names[t.id]}:{t.count}" for t in m.tex_ids)
        lines.append(
            "\t".join(
                [
                    name,
                    entry_path,
                    str(index),
                    m.name,
                    str(len(m.vertices)),
                    str(len(m.triangles)),
                    digest("<f", (c for v in summed_in_f32(m.vertices) for c in v)),
                    digest("<f", (c for v in m.normals for c in v)),
                    digest("<f", (c for v in m.uvs for c in v)),
                    digest("<f", (c for v in m.uvs2 for c in v)),
                    digest("<I", (i for t in m.triangles for i in t)),
                    runs,
                ]
            )
        )
    return lines


def python_lines(folder: Path, tools: str) -> list[str]:
    jobs = []
    for bundle in sorted(folder.glob("*.pigg")):
        for entry in PiggArchive(bundle).entries:
            lower = entry.path.lower()
            if lower.startswith("player_library/") and lower.endswith(".geo"):
                jobs.append((str(bundle), entry.path, tools))
    with ProcessPoolExecutor(max_workers=os.cpu_count()) as pool:
        return [
            line for lines in pool.map(hash_file, jobs, chunksize=4) for line in lines
        ]


def rust_lines(folder: Path) -> list[str]:
    command = ["cargo", "run", "-q", "--release", "-p", "coh_costume"]
    command += ["--example", "geo_hashes", "--", str(folder)]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"the Rust geo_hashes failed:\n{result.stderr}")
    return result.stdout.splitlines()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("folders", nargs="+", type=Path)
    parser.add_argument("--blender-tools", default="~/Github/CoH-Blender-Tools")
    args = parser.parse_args()
    tools = str(Path(args.blender_tools).expanduser())
    failed = False
    for folder in args.folders:
        folder = folder.expanduser()
        python = python_lines(folder, tools)
        rust = rust_lines(folder)
        errors = [line for line in rust if "\tERROR\t" in line]
        meshes = len([line for line in python if "\tERROR\t" not in line])
        files = len({tuple(line.split("\t")[:2]) for line in python})
        mismatched = [(a, b) for a, b in zip(python, rust, strict=False) if a != b]
        mismatched += [(a, "") for a in python[len(rust) :]]
        mismatched += [("", b) for b in rust[len(python) :]]
        for a, b in mismatched[:5]:
            print(f"  python: {a[:200]}\n  rust:   {b[:200]}")
        print(
            f"{folder}: {files} files, {meshes} meshes (Python), {len(rust)} lines (Rust), "
            f"{len(errors)} Rust errors, {len(mismatched)} mismatched"
        )
        failed |= bool(mismatched)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
