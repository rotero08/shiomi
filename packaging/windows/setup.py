"""Makes the download for Windows: one program that installs Shiomi. It is `shiomi-setup.exe` (crates/setup) with all files
of the packed folder behind it.

Usage: python3 -I packaging/windows/setup.py SHIOMI.zip shiomi-setup.exe Shiomi-Setup.exe   (build.sh calls it)
"""

import hashlib
import pathlib
import re
import sys
import zipfile
import zlib


def main():
    pack, alone, target = map(pathlib.Path, sys.argv[1:])
    with zipfile.ZipFile(pack) as all_files:
        files = {name.removeprefix("Shiomi/"): all_files.read(name) for name in all_files.namelist()}
    builds = set(re.findall(rb"shiomi-build:(\d{12});", files["shiomi.exe"]))
    if len(builds) != 1:
        sys.exit("The program does not know its own number. Build it with packaging/windows/build.sh.")

    def number(value):
        return int(value).to_bytes(8, "little")

    # What stands here is read by crates/setup/src/pack.rs.
    parts = [part for name, content in files.items() for part in (name.encode(), content)]
    packed = zlib.compress(b"".join(number(len(part)) + part for part in parts), 9)
    whole = alone.read_bytes() + packed + number(len(packed)) + number(builds.pop()) + b"shiomi-files-01\n"
    target.write_bytes(whole)
    print(f"{len(whole):>12,}  {target}\nsha256 {hashlib.sha256(whole).hexdigest()}")


main()
