"""Puts the finished programs for Windows into one file to download, with the licences and a short note.

Usage: python3 -I packaging/windows/zip.py FOLDER-OF-THE-PROGRAMS FOLDER-FOR-THE-FILE   (build.sh calls it)
"""

import hashlib
import os
import pathlib
import re
import subprocess
import sys
import time
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
# The app looks for ShioCore's program beside itself.
PROGRAMS = ("shiomi.exe", "shiocore-windows.exe")


def for_notepad(text):
    """Windows' own editor shows every text right that begins with this sign and ends its lines like this."""
    return ("\ufeff" + "\r\n".join(text.splitlines()) + "\r\n").encode()


def files(built):
    for name in PROGRAMS:
        yield name, (built / name).read_bytes()
    yield "READ ME.txt", for_notepad((HERE / "read-me.txt").read_text())
    command = [sys.executable, "-I", PROJECT / "packaging/licences.py", "windows"]
    others = subprocess.run(command, check=True, capture_output=True).stdout.decode()
    texts = {
        "GPL-3.0.txt": (PROJECT / "LICENSE").read_text(),
        "OFL.txt": (PROJECT / "crates/look/fonts/OFL.txt").read_text(),
        "THIRD-PARTY.txt": others,
    }
    for name, text in texts.items():
        yield "licences/" + name, for_notepad(text)


def main():
    built, out = map(pathlib.Path, sys.argv[1:])
    version = re.search(r'^version = "(.+?)"', (PROJECT / "Cargo.toml").read_text(), re.MULTILINE).group(1)
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"Shiomi-{version}-Windows.zip"
    # The date is the one of the programs, not of now, so the same programs give the same contents again.
    # `SOURCE_DATE_EPOCH` is the usual name for another date.
    newest = max((built / name).stat().st_mtime for name in PROGRAMS)
    moment = time.gmtime(int(os.environ.get("SOURCE_DATE_EPOCH", newest)))[:6]
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as pack:
        for name, content in files(built):
            about = zipfile.ZipInfo("Shiomi/" + name, moment)
            (about.compress_type, about.external_attr) = (zipfile.ZIP_DEFLATED, 0o644 << 16)
            pack.writestr(about, content)
            print(f"{len(content):>12,}  {name}")
    print(f"{target.stat().st_size:>12,}  {target}\nsha256 {hashlib.sha256(target.read_bytes()).hexdigest()}")


main()
