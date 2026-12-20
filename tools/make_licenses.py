import json
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INTRO = """Narcoleptic
===========

This game was made with Narcoleptic, https://github.com/xyzmsl/narcoleptic,
which is available under the MIT license or the Apache License 2.0.

It contains the libraries below. The source code of each of them is at
https://crates.io/crates/NAME/VERSION.
"""


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout


used = set()
for target in ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu"):
    for kind in (["normal"], ["normal,build", "-i", "luau0-src"]):
        tree = run("cargo", "tree", "-p", "player", "-p", "server", "--target", target,
                   "--prefix", "none", "--format", "{p}", "-e", *kind)
        lines = [line for line in tree.splitlines() if line.strip()]
        used |= {tuple(line.split()[:2]) for line in (lines if kind == ["normal"] else lines[:1])}
packages = json.loads(run("cargo", "metadata", "--format-version", "1"))["packages"]
texts = defaultdict(list)
missing = []
shown = {}
for package in sorted(packages, key=lambda package: (package["name"], package["version"])):
    name = f'{package["name"]} {package["version"]}'
    if package["source"] is None or (package["name"], "v" + package["version"]) not in used:
        continue
    folder = Path(package["manifest_path"]).parent
    files = [
        file
        for file in sorted(folder.rglob("*"))
        if file.is_file()
        and file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "OFL", "UFL"))
        and file.suffix.lower() in ("", ".txt", ".md", ".mit", ".apache", ".zlib")
    ]
    title = f'{name} ({package["license"]})'
    if not files:
        missing.append(f'{title}, by {", ".join(author.split(" <")[0] for author in package["authors"]) or "its authors"}')
    found = {}
    for file in files:
        text = file.read_text(errors="replace").strip().replace("\r\n", "\n")
        found[" ".join(text.split()).lower()] = text
    for key, text in found.items():
        shown.setdefault(key, text)
        texts[key].append(title)

parts = [INTRO]
if missing:
    parts.append("These libraries come without a copy of their license. The texts of the MIT license and "
                 "the\nApache License 2.0 are below.\n\n" + "\n".join(missing))
parts.append("Narcoleptic\n\n" + (ROOT / "LICENSE-MIT").read_text().strip())
parts.append((ROOT / "LICENSE-APACHE").read_text().strip("\n"))
for key, names in sorted(texts.items(), key=lambda item: item[1]):
    parts.append("\n".join(names) + "\n\n" + shown[key])
(ROOT / "editor" / "licenses.txt").write_text(("\n\n" + "-" * 78 + "\n\n").join(parts) + "\n")
print(len(used), "libraries,", len(texts), "different texts,", len(missing), "without a text")
