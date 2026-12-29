"""Puts the finished programs for Linux into one file to download, with the licences and a short note.

Usage: python3 -I packaging/linux/pack.py FOLDER-OF-THE-PROGRAMS FOLDER-FOR-THE-FILE   (build.sh calls it)
"""

import gzip
import hashlib
import io
import os
import pathlib
import re
import subprocess
import sys
import tarfile

HERE = pathlib.Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
# The app looks for ShioCore's program beside itself.
PROGRAMS = ("shiomi", "shiocore-screen")


def files(built):
    """Name, contents and rights of everything in the folder."""
    for name in PROGRAMS:
        yield name, (built / name).read_bytes(), 0o755
    # From the system that it was built in.
    for library in sorted((built / "lib").glob("*.so.*")):
        yield f"lib/{library.name}", library.read_bytes(), 0o644
    yield "READ ME.txt", (HERE / "read-me.txt").read_bytes(), 0o644
    others = subprocess.run([sys.executable, "-I", PROJECT / "packaging/licences.py"], check=True, capture_output=True)
    yield "licences/GPL-3.0.txt", (PROJECT / "LICENSE").read_bytes(), 0o644
    yield "licences/OFL.txt", (PROJECT / "crates/look/fonts/OFL.txt").read_bytes(), 0o644
    yield "licences/THIRD-PARTY.txt", others.stdout, 0o644
    for text in sorted((built / "lib").glob("*.txt")):
        yield f"licences/{text.name}", text.read_bytes(), 0o644


def main():
    built, out = map(pathlib.Path, sys.argv[1:])
    version = re.search(r'^version = "(.+?)"', (PROJECT / "Cargo.toml").read_text(), re.MULTILINE).group(1)
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"Shiomi-{version}-Linux.tar.gz"
    # The date is the one of the programs, not of now, so the same programs give the same file again.
    # `SOURCE_DATE_EPOCH` is the usual name for another date.
    moment = int(os.environ.get("SOURCE_DATE_EPOCH", max((built / name).stat().st_mtime for name in PROGRAMS)))
    pack = io.BytesIO()
    with tarfile.open(fileobj=pack, mode="w", format=tarfile.GNU_FORMAT) as folder:
        for name, content, rights in files(built):
            about = tarfile.TarInfo("Shiomi/" + name)
            (about.size, about.mode, about.mtime) = (len(content), rights, moment)
            folder.addfile(about, io.BytesIO(content))
            print(f"{len(content):>12,}  {name}")
    target.write_bytes(gzip.compress(pack.getvalue(), 9, mtime=0))
    print(f"{target.stat().st_size:>12,}  {target}\nsha256 {hashlib.sha256(target.read_bytes()).hexdigest()}")


main()
