"""Lists every English sentence that Shiomi shows and that has no Spanish one yet (--all: every sentence).

usage: python3 crates/look/words/sentences.py
"""

import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
TEXT = r'"((?:[^"\\]|\\.)*)"'
# Names that are the same in every language, words that only programs read, and files that show nothing to people.
SAME = {"Shiomi", "English", "Español", "Lanczos", "FSR 1", "{}×{}", "Tab", "Enter", "Super", "Win", "Alt", "Ctrl"}
SAME |= {"Notify", "Inhibit", "UnInhibit", "PPid:", "SteamLaunch", "SteamAppId", "Pictures", "Field", "Shiorin Sora", "TaskbarCreated", "SystemUsesLightTheme", "Yu Gothic UI"}
SILENT = {"single.rs", "logfile.rs", "steam.rs", "about.rs"}


def inside(code, start):
    """What stands between a bracket that opened just before `start` and the one that closes it."""
    depth, at = 1, start
    while depth and at < len(code):
        depth += {"(": 1, ")": -1}.get(code[at], 0)
        at += 1
    return code[start:at]


def sentences():
    found = {}
    for file in sorted(HERE.parent.parent.glob("shiomi/src/**/*.rs")) + sorted(HERE.parent.glob("src/*.rs")):
        if file.name in SILENT:
            continue
        code = file.read_text().split("#[cfg(test)]")[0]
        sure = {m.start(1) for m in re.finditer(rf"\btf?\(\s*{TEXT}", code)}
        for call in re.finditer(r"\bt\(", code):
            whole = inside(code, call.end())
            sure |= {call.end() + m.start(1) for m in re.finditer(TEXT, whole)}
        for match in re.finditer(TEXT, code):
            text, line = match.group(1), code[code.rfind("\n", 0, match.start()) + 1 : match.start()]
            if "//" in line or "log::" in line or "assert!(" in line or text in SAME:
                continue
            looks_like_one = re.match(r"[A-Z“][\w’'“”-]*([ .:,|…×?!]|$)", text) and re.search("[a-z]", text)
            if match.start(1) in sure or (looks_like_one and not re.search(r"\{\w", text)):
                found.setdefault(re.sub(r"\\(.)", r"\1", text), file.name)
    return found


def table():
    lines = (HERE / "es.tsv").read_text().splitlines()
    return dict(line.split("\t", 1) for line in lines if "\t" in line and not line.startswith("#"))


if __name__ == "__main__":
    have, every = table(), sentences()
    missing = [text for text in every if text not in have]
    for text in every if "--all" in sys.argv else missing:
        print(f"{every[text]}\t{text}")
    # The engine's reasons are in its own code, and some short words only get to t() on a detour.
    code = "".join(file.read_text() for file in HERE.parent.parent.glob("*/src/**/*.rs"))
    unused = [text for text in have if text not in every and f'"{text}"' not in code]
    if unused:
        print("\nNot used any more:", *unused, sep="\n  ", file=sys.stderr)
    sys.exit(bool(missing))
