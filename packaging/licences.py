#!/usr/bin/env python3
"""Collects the licences of the libraries that are built into the program.

    python3 packaging/licences.py x86_64-unknown-linux-gnu THIRD-PARTY-LICENCES.txt

Nearly all of them ask that their copyright notice goes along with every copy. The build puts the file
into the downloads. Libraries that only make the build work are listed too: rather one too many.
"""
import json
import pathlib
import re
import subprocess
import sys

NAMES = re.compile(r"(?i)^(licen[cs]e|copying|copyright|notice|unlicense)")


def main(target, out):
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        check=True, stdout=subprocess.PIPE).stdout)
    used = {n["id"] for n in meta["resolve"]["nodes"]}
    ours = set(meta["workspace_members"])
    packages = sorted((p for p in meta["packages"] if p["id"] in used - ours), key=lambda p: (p["name"], p["version"]))

    texts, lines, bare = {}, [], []
    for p in packages:
        name = f'{p["name"]} {p["version"]}'
        if not (p["license"] or p["license_file"]):
            sys.exit(f"{name} names no licence: look at it before it is given to anyone")
        lines.append(f'{name}: {p["license"] or p["license_file"]} ({p["repository"] or "crates.io"})')
        folder = pathlib.Path(p["manifest_path"]).parent
        files = [f for f in sorted(folder.iterdir()) if f.is_file() and NAMES.match(f.name)]
        if not files:
            bare.append(f'{name}: {p["license"]}; by {", ".join(re.sub(r" *<.*?>", "", a) for a in p["authors"]) or "its contributors"}')
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(text, []).append(name)

    rule = "\n\n" + "=" * 80 + "\n"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("creative-island contains these libraries. Where a licence offers a choice (OR), any of them may be taken.\n\n")
        f.write("\n".join(lines))
        if bare:
            f.write("\n\nThese come without a file with their licence; it is the usual text of that name:\n\n" + "\n".join(bare))
        for text, names in texts.items():
            f.write(rule + ", ".join(dict.fromkeys(names)) + "\n\n" + text)
        f.write("\n")
    print(f"{out}: {len(packages)} libraries, {len(texts)} texts, {len(bare)} without a text")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
