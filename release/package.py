"""Packages the three builds for a release, with the licences of the libraries in them, and writes its notes.

usage: python package.py <version> <last release's tag> <folder of builds> <folder to write>
The builds are windows/snatcher.exe, linux/snatcher, android/Snatcher.apk and, if there is one, extras/*.zip (the
subtitles and hints). The notes go beside the folder written, as <folder>-notes.md.
"""
import hashlib
import io
import json
import re
import shutil
import subprocess
import sys
import tarfile
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent

def libraries():
    """Every crate in any of the three, by name and version, as cargo describes them."""
    found = {}
    for folder, target in (("snatcher-rs", "x86_64-pc-windows-msvc"), ("snatcher-rs", "x86_64-unknown-linux-gnu"), ("snatcher-android", "aarch64-linux-android")):
        out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], cwd=ROOT / folder, check=True, capture_output=True).stdout
        m = json.loads(out)
        used = {n["id"] for n in m["resolve"]["nodes"]}
        found |= {(p["name"], p["version"]): p for p in m["packages"] if p["id"] in used and p["source"]}
    return found

def licences():
    lines, texts = ["Libraries used by this program, and their licences.\n"], {}
    def add(who, file):
        texts.setdefault(file.read_text(encoding="utf8", errors="replace").strip(), []).append(who)
    add("Lola Retro CRT shaders (altered)", ROOT / "snatcher-rs" / "shaders" / "lola-retro" / "LICENSE")
    for (name, version), p in sorted(libraries().items()):
        folder = Path(p["manifest_path"]).parent
        files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE"))]
        if name == "sdl3-src":
            files += sorted((folder / "SDL").glob("LICENSE*"))
        line = f"{name} {version}: {p['license'] or 'see its text'}"
        if not files:
            line += f" (no licence text in its package; by {', '.join(p['authors']) or 'its authors'}, {p['repository'] or 'https://crates.io/crates/' + name})"
        lines.append(line)
        for f in files:
            add(f"{name} {version}", f)
    for text, who in texts.items():
        lines.append("\n" + "=" * 78 + "\n" + ", ".join(dict.fromkeys(who)) + "\n\n" + text)
    text = "\n".join(lines)
    if "Sam Lantinga" not in text:
        sys.exit("SDL's licence wasn't found")
    return text + "\n"

def changes(last):
    """What's changed in the game since the last release, from the commits' titles."""
    out = subprocess.run(["git", "log", "--no-merges", "--format=- %s", f"{last}..HEAD", "--", "snatcher-rs", "snatcher-android"], cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf8").stdout
    return out.strip() or "- No changes to the game itself"

def main():
    version, last, built, dist = sys.argv[1], sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4])
    shutil.rmtree(dist, ignore_errors=True)
    dist.mkdir(parents=True)
    base = f"snatcher-v{version}"
    texts = {"README.txt": (HERE / "README.txt").read_text(encoding="utf8"), "LICENSE.txt": (ROOT / "LICENSE").read_text(encoding="utf8"), "LICENSES.txt": licences()}

    with zipfile.ZipFile(dist / f"{base}-windows-x64.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(built / "windows" / "snatcher.exe", "snatcher/snatcher.exe")
        for name, text in texts.items():
            z.writestr(f"snatcher/{name}", text.replace("\n", "\r\n"))
    with tarfile.open(dist / f"{base}-linux-x64.tar.gz", "w:gz") as t:
        for name, data, mode in [("snatcher", (built / "linux" / "snatcher").read_bytes(), 0o755)] + [(n, x.encode(), 0o644) for n, x in texts.items()]:
            i = tarfile.TarInfo(f"snatcher/{name}")
            i.size, i.mode, i.mtime = len(data), mode, int(time.time())
            t.addfile(i, io.BytesIO(data))
    shutil.copyfile(built / "android" / "Snatcher.apk", dist / f"{base}-android.apk")
    extras = list((built / "extras").glob("*.zip"))
    if extras:
        shutil.copyfile(extras[0], dist / f"{base}-subtitles-and-hints.zip")
    (dist / "LICENSES.txt").write_bytes(texts["LICENSES.txt"].encode())
    sums = "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in sorted(dist.iterdir()))
    (dist / "SHA256SUMS.txt").write_bytes(sums.encode())

    notes = (HERE / "notes.md").read_text(encoding="utf8")
    # the parts about the subtitles and hints go when there are none
    notes = re.sub(r"<!-- extras -->\n(.*?)<!-- /extras -->\n", r"\1" if extras else "", notes, flags=re.S)
    notes = notes.replace("{version}", version).replace("{last}", last).replace("{changes}", changes(last))
    dist.with_name(dist.name + "-notes.md").write_bytes(notes.encode())

if __name__ == "__main__":
    main()
