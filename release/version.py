"""Prints the next release's version and the last one's tag, for the workflow: see .github/workflows/release.yml."""
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

def next_version(tags, cargo):
    """`tags`: every tag; `cargo`: Cargo.toml's version. Returns (the next version, the last release's tag)."""
    done = sorted(tuple(map(int, m.groups())) for t in tags if (m := re.fullmatch(r"v(\d+)\.(\d+)\.(\d+)", t)))
    major, minor, patch = done[-1]
    new = max((major, minor, patch + 1), tuple(map(int, cargo.split("."))))
    return "%d.%d.%d" % new, "v%d.%d.%d" % done[-1]

if __name__ == "__main__":
    tags = subprocess.run(["git", "tag"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.split()
    cargo = tomllib.loads((ROOT / "snatcher-rs" / "Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    version, last = next_version(tags, cargo)
    print(f"version={version}\nlast={last}")
