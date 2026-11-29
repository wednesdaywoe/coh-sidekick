#!/usr/bin/env python3
"""Comments may not grow, and may not cite what nothing can resolve.

**Why this exists.** The tree sat at 25% comment lines with 1,349 multi-line blocks, 1,035
mentions of 264 decision ids that resolve to no worklog item, 214 dated measurements and 184
references to lines in a TypeScript tree that is not in this repository. Every one of those was
written by following the rule in `code-style.md` §7 -- explain why, with its source -- one
evidence paragraph at a time. None of it ever contradicted a test, so nothing ever stopped it.

**The ratchet, not a rule.** `comment-budget.json` is the per-file allowance measured on the
commit that added this script. A file may trade lines between kinds, and a file's allowance must
be lowered by hand as it is cleaned; no file may exceed it, and a file that is not listed starts
at zero. That is the same shape as the register entries in §11 and `help.rs`'s roster: red is
always new, never inherited.

**What each count means.** `lines` is every `//` line, doc comments included -- the blunt
number, so prose cannot move into `//!` headers to escape it. `dead_ids` is an id-shaped token in
a comment that is not an `id` or `plan` in `worklog.jsonl`; prose that merely mentions an old id
does not launder it. `dates` is an ISO date unless it sits inside quotes or backticks, where it
is a wire or database spelling the code depends on. `beta_refs` is `name.ts:123`, a pointer into
a tree nobody can open.

**How to grade it**: `--self-test` runs the real rules over one fixture per violation plus a
clean file, and checks that the clean one passes.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUDGET = Path(__file__).with_name("comment-budget.json")

ID_RE = re.compile(r"\b((?:[A-Z]{2,6}[A-Z0-9]*)-?\d{1,3}[a-z]?)\b")
DATE_RE = re.compile(r"(?<![\"'`])\b(\d{4}-\d{2}-\d{2})\b(?![\"'`])")
BETA_RE = re.compile(r"\b\w+\.(?:tsx|ts|jsx|js):\d+")
NOT_IDS = {"SHA-1", "SHA-256", "UTF-8", "utf-8", "ASCII"}


def comment_lines(text: str):
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("//"):
            yield s


def known_ids(root: Path) -> set[str]:
    """Every id and plan name the worklog defines -- not every string it mentions."""
    ids = set()
    path = root / "worklog.jsonl"
    if not path.exists():
        return ids
    for line in path.read_text(errors="ignore").splitlines():
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        for key in ("id", "plan", "was"):
            value = entry.get(key)
            if isinstance(value, str):
                ids.add(value)
    return ids


def measure(path: Path, ids: set[str]) -> dict[str, int]:
    counts = {"lines": 0, "dead_ids": 0, "beta_refs": 0, "dates": 0}
    text = path.read_text(errors="ignore")
    for s in comment_lines(text):
        body = s.lstrip("/! ")
        counts["lines"] += 1
        counts["beta_refs"] += len(BETA_RE.findall(body))
        counts["dates"] += len(DATE_RE.findall(body))
        for token in ID_RE.findall(body):
            if token in NOT_IDS or token in ids:
                continue
            counts["dead_ids"] += 1
    return counts


def rust_files(root: Path):
    out = subprocess.run(["git", "ls-files", "crates"], cwd=root,
                         capture_output=True, text=True).stdout.split()
    return [root / f for f in out if f.endswith(".rs")]


def survey(root: Path) -> dict[str, dict[str, int]]:
    ids = known_ids(root)
    return {str(p.relative_to(root)): measure(p, ids) for p in rust_files(root)}


def check(root: Path) -> int:
    allowance = json.loads(BUDGET.read_text())["files"]
    actual = survey(root)
    failing, tightening, unknown = [], [], []
    for path, counts in actual.items():
        allowed = allowance.get(path)
        if allowed is None:
            unknown.append(path)
            continue
        over = {k: (allowed[k], v) for k, v in counts.items() if v > allowed[k]}
        if over:
            failing.append((path, over))
        elif any(v < allowed[k] for k, v in counts.items()):
            tightening.append(path)
    for path, over in sorted(failing):
        detail = ", ".join(f"{k} {have} > {limit}" for k, (limit, have) in over.items())
        print(f"  {path}: {detail}")
    if unknown:
        for path in sorted(unknown):
            counts = actual[path]
            if any(counts.values()):
                print(f"  {path}: not in the budget, and has {counts}")
        failing += [(p, {}) for p in unknown if any(actual[p].values())]
    if tightening:
        print(f"{len(tightening)} files are under their allowance; run --write to tighten")
    if failing:
        print(f"comment budget: {len(failing)} file(s) over allowance")
        return 1
    print(f"comment budget: {len(actual)} rust files within allowance")
    return 0


def write(root: Path) -> int:
    state = survey(root)
    files = {path: counts for path, counts in sorted(state.items()) if any(counts.values())}
    BUDGET.write_text(json.dumps({"files": files}, indent=1, sort_keys=True) + "\n")
    print(f"wrote {BUDGET.relative_to(root)}: {len(files)} files, "
          f"{sum(c['lines'] for c in files.values())} comment lines")
    return 0


SELF_TEST = {
    "clean.rs": "//! A module.\n//\n// The rule lives in main-menu-1.\npub fn f() {}\n",
    "dead_id.rs": "// RB4d turned this into a fork.\n",
    "date.rs": "// measured 2026-09-16, closing first did nothing.\n",
    "format_date.rs": "/// `2026-09-16T12:27:00+00:00` is what PostgREST sends back.\n",
    "beta.rs": "// the beta's Header.tsx:1061 does this.\n",
}


def self_test() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "worklog.jsonl").write_text(
            json.dumps({"do": "open", "id": "main-menu-1", "plan": "main-menu"}) + "\n")
        for name, body in SELF_TEST.items():
            (root / name).write_text(body)
        ids = known_ids(root)
        got = {name: measure(root / name, ids) for name in SELF_TEST}
    expected = {
        "clean.rs": {"lines": 3, "dead_ids": 0, "beta_refs": 0, "dates": 0},
        "dead_id.rs": {"lines": 1, "dead_ids": 1, "beta_refs": 0, "dates": 0},
        "date.rs": {"lines": 1, "dead_ids": 0, "beta_refs": 0, "dates": 1},
        "format_date.rs": {"lines": 1, "dead_ids": 0, "beta_refs": 0, "dates": 0},
        "beta.rs": {"lines": 1, "dead_ids": 0, "beta_refs": 1, "dates": 0},
    }
    for name, want in expected.items():
        if got[name] != want:
            print(f"self-test FAILED {name}: {got[name]} != {want}")
            return 1
    print(f"self-test passed: {len(expected)} fixtures")
    return 0


def main(argv: list[str]) -> int:
    if "--self-test" in argv:
        return self_test()
    if "--write" in argv:
        return write(ROOT)
    return check(ROOT)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
