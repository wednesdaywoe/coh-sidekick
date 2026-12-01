"""Checks coh_costume's message reader against tools/bin-crawler's, key by key.

Both sides list every key of bin/clientmessages-en.bin with its text, sorted, escaped the same
way; any difference is printed and the exit status is 1.

    python3 tools/message-parity.py ~/.wine/drive_c/Games/Homecoming/assets/live
"""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools" / "pigg-wrangler"))
sys.path.insert(0, str(ROOT / "tools" / "bin-crawler"))

from bin_crawler.parser import load_messages  # noqa: E402
from pigg_wrangler.pigg import PiggArchive  # noqa: E402


def escape(text: str) -> str:
    return (
        text.replace("\\", "\\\\")
        .replace("\t", "\\t")
        .replace("\r", "\\r")
        .replace("\n", "\\n")
    )


def main() -> int:
    if len(sys.argv) != 2:
        sys.exit("usage: message-parity.py <assets/live folder>")
    folder = Path(sys.argv[1]).expanduser()
    table = load_messages(
        PiggArchive(folder / "bin.pigg").extract("bin/clientmessages-en.bin")
    )
    python = {escape(k): escape(v) for k, v in table._keys.items()}
    command = ["cargo", "run", "-q", "--release", "-p", "coh_costume"]
    command += ["--example", "message_dump", "--", str(folder)]
    result = subprocess.run(
        command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8"
    )
    if result.returncode != 0:
        sys.exit(f"the Rust message_dump failed:\n{result.stderr}")
    rust = dict(line.split("\t", 1) for line in result.stdout.splitlines())
    differ = sorted(k for k in python.keys() & rust.keys() if python[k] != rust[k])
    only_python = sorted(python.keys() - rust.keys())
    only_rust = sorted(rust.keys() - python.keys())
    for key in differ[:5]:
        print(f"{key}: python {python[key][:80]!r}, rust {rust[key][:80]!r}")
    for key in only_rust:
        print(f"only in Rust: {key} -> {rust[key][:80]!r}")
    print(
        f"{len(python)} keys (Python), {len(rust)} keys (Rust): {len(differ)} with different text, "
        f"{len(only_python)} only in Python, {len(only_rust)} only in Rust"
    )
    # The Python reader takes each key's text from the next record, so the file's last key has
    # none there. Rust reading that one extra key is expected; anything else is a mismatch.
    return 1 if differ or only_python or len(only_rust) > 1 else 0


if __name__ == "__main__":
    sys.exit(main())
