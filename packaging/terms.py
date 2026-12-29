#!/usr/bin/env python3
"""The text to accept in the Windows setup: TERMS.md and the licence, as one RTF file.

    python3 packaging/terms.py target/terms.rtf
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WEB = "https://github.com/Behind-mask/creative-island"


def plain(s):
    out = []
    for c in s:
        if c in "\\{}":
            out.append("\\" + c)
        elif ord(c) < 128:
            out.append(c)
        else:  # UTF-16, as signed numbers
            b = c.encode("utf-16-le")
            out += [f"\\u{int.from_bytes(b[i:i + 2], 'little', signed=True)}?" for i in range(0, len(b), 2)]
    return "".join(out)


def words(s):
    """**bold**, *italic* and [links](…): those to our own pages keep only their words."""
    s = re.sub(r"\[([^\]]+)\]\((https?://[^)]+)\)", lambda m: m[1] if m[2].startswith(WEB) else f"{m[1]} ({m[2]})", s)
    s = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", s)
    s = plain(s)
    s = re.sub(r"\*\*(.+?)\*\*", r"{\\b \1}", s)
    return re.sub(r"\*(.+?)\*", r"{\\i \1}", s)


def blocks(text):
    """Paragraphs and points, each on one line."""
    for part in re.split(r"\n\s*\n", text.strip()):
        for line in re.split(r"\n(?=- |#)", part):
            yield " ".join(line.split())


def rtf(terms, licence):
    out = []
    for b in blocks(terms):
        if m := re.match(r"(#+) (.*)", b):
            size = 28 if len(m[1]) == 1 else 22
            out.append(rf"\pard\sb160\sa80\b\fs{size} {words(m[2])}\b0\fs18\par")
        elif b.startswith("- "):
            out.append(rf"\pard\fi-200\li300\sa60 \bullet  {words(b[2:])}\par")
        else:
            out.append(rf"\pard\sa120 {words(b)}\par")
    out.append(r"\pard\sb240\sa80\b\fs22 The licence\b0\fs18\par")
    out += [rf"\pard\sa120 {plain(b)}\par" for b in blocks(licence)]
    out.append(rf"\pard\sb160\sa80 {{\b Privacy:}} the program has no account, no advertising and no tracking. The whole policy: {WEB}/blob/main/PRIVACY.md\par")
    return "{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fswiss Segoe UI;}}\\f0\\fs18\n" + "\n".join(out) + "\n}\n"


if __name__ == "__main__":
    read = lambda n: (ROOT / n).read_text(encoding="utf-8")
    to = pathlib.Path(sys.argv[1])
    to.parent.mkdir(parents=True, exist_ok=True)
    to.write_text(rtf(read("TERMS.md"), read("LICENSE")), encoding="ascii", newline="\r\n")
