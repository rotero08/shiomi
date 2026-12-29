"""Writes the licences of everything that is built into the programs, for the package.

Usage: python3 -I packaging/licences.py > THIRD-PARTY.txt   (needs cargo, and the libraries in cargo's own folder)
       python3 -I packaging/licences.py windows > THIRD-PARTY.txt   (the same for the version for Windows)
"""

import collections
import itertools
import json
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent.parent
BEGINNINGS = ("license", "licence", "copying", "notice", "copyright", "unlicense")
WINDOWS = sys.argv[1:] == ["windows"]
# What is not a Rust library. The texts of the first ones lie in the package too.
OTHERS = [
    ("CuNNy, four trained filters", "GPL-3.0-or-later, https://github.com/funnyplanter/CuNNy"),
    ("ArtCNN, two trained filters", "MIT, https://github.com/Artoriuz/ArtCNN, its text stands below"),
    ("FidelityFX Super Resolution 1", "MIT, https://github.com/GPUOpen-Effects/FidelityFX-FSR, its text stands below"),
    ("Sora", "SIL Open Font License 1.1, see OFL.txt"),
    ("Rust's own library", "MIT or Apache-2.0, https://github.com/rust-lang/rust, its text stands below"),
]
if WINDOWS:
    OTHERS.append(("The start of a program", "from MinGW-w64, https://www.mingw-w64.org, its text stands below"))
else:
    OTHERS.append(("Smithay, with small repairs", "MIT, https://github.com/Smithay/smithay, among the libraries below"))


# Their texts stand at the top of these files.
HEADS = {
    "ArtCNN": "crates/filters/models/ArtCNN-C4F16.glsl",
    "FidelityFX Super Resolution 1": "crates/filters/src/fsr.rs",
}


def others():
    """Name and text of everything that is no Rust library and brings its text in a file."""
    yield from ((name, head(file)) for name, file in HEADS.items())
    rust = subprocess.run(["rustc", "--print", "sysroot"], cwd=HERE, check=True, capture_output=True, text=True).stdout
    mit = pathlib.Path(rust.strip()) / "share/doc/rust/licenses/MIT.txt"
    yield "Rust's own library", mit.read_text().strip().replace("<year> <copyright holders>", "The Rust Project Contributors")
    if WINDOWS:
        yield "The start of a program", (HERE / "packaging/windows/MinGW-w64-runtime.txt").read_text().strip()


def head(file):
    """The comment at the top of a file. In a filter the instructions for the player follow, as "//!DESC"."""
    lines = (HERE / file).read_text().splitlines()
    top = itertools.takewhile(lambda line: not line or re.match(r"//(!? |!?$)", line), lines)
    return "\n".join(re.sub(r"^//!? ?", "", line) for line in top).strip()


def libraries():
    """All libraries that end up in the programs. Tools for building and testing are not among them."""
    system, engine = (
        ("x86_64-pc-windows-gnu", "shiocore-windows") if WINDOWS else ("x86_64-unknown-linux-gnu", "shiocore-screen")
    )
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", system]
    data = json.loads(subprocess.run(command, cwd=HERE, check=True, capture_output=True).stdout)
    needs = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
    known = {pack["id"]: pack for pack in data["packages"]}
    own = set(data["workspace_members"])
    # Only these two are given to people. The engine of the other system is not among them.
    seen, waiting = set(), [one for one in own if known[one]["name"] in ("shiomi", engine)]
    while waiting:
        one = waiting.pop()
        if one not in seen:
            seen.add(one)
            waiting += [d["pkg"] for d in needs[one] if any(kind["kind"] is None for kind in d["dep_kinds"])]
    return sorted((known[one] for one in seen - own), key=lambda pack: (pack["name"], pack["version"]))


def texts(pack):
    folder = pathlib.Path(pack["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(BEGINNINGS)]
    if pack["license_file"]:
        files.append(folder / pack["license_file"])
    # With "MIT OR Apache-2.0" one of both is enough, and the short one names the people.
    if "MIT" in (pack["license"] or "") and " AND " not in pack["license"]:
        files = [f for f in files if "mit" in f.name.lower() or "notice" in f.name.lower()] or files
    return {f.resolve().read_text(errors="replace").strip() for f in files}


def main():
    users, bare = collections.defaultdict(list), []
    packs = libraries()
    for pack in packs:
        name = f"{pack['name']} {pack['version']} ({pack['license'] or 'see its text'})"
        found = texts(pack)
        # In the same order each time, so that the same programs give the same file.
        for text in sorted(found):
            users[" ".join(text.split())].append((name, text))
        if not found:
            people = ", ".join(pack["authors"]) or "its authors"
            bare.append(f"{name}, by {people}. {pack['repository'] or ''}".strip())
    out = sys.stdout
    out.write("Shiomi and ShioCore are made with the work of many others. These are their licences.\n\n")
    out.writelines(f"{name:35}{licence}\n" for name, licence in OTHERS)
    out.write(f"\n{len(packs)} Rust libraries are built in as well. All texts follow.\n")
    for name, text in others():
        out.write("\n" + "=" * 80 + "\n" + name + "\n" + "-" * 80 + "\n" + text + "\n")
    for group in sorted(users.values(), key=lambda group: (-len(group), *group[0])):
        out.write("\n" + "=" * 80 + "\n" + "\n".join(sorted(name for name, _ in group)) + "\n" + "-" * 80 + "\n")
        out.write(group[0][1] + "\n")
    out.write("\n" + "=" * 80 + "\nThese come without a text of their own, only with the name of their licence:\n")
    out.write("\n".join(bare) + "\n")


main()
