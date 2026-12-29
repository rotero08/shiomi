"""Makes what a running Shiomi for Windows looks for on the website, out of the finished file to download.

Usage: python3 -I packaging/windows/update.py SHIOMI.zip KEY.pem FOLDER
FOLDER gets `latest` (a signature, and the list of all files with their sums) and `files/SUM` (each file, packed).
KEY.pem is the secret half of the key in crates/shiomi/src/windows/sums.rs. It needs openssl.
"""

import hashlib
import json
import pathlib
import re
import subprocess
import sys
import zipfile
import zlib


def signed(text, key):
    """The two numbers of the signature behind each other, as Windows wants them. openssl packs them into a small tree."""
    tree = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key], input=text, check=True, capture_output=True).stdout
    at, numbers = 2, b""
    for _ in range(2):
        size = tree[at + 1]
        numbers += int.from_bytes(tree[at + 2 : at + 2 + size], "big").to_bytes(32, "big")
        at += 2 + size
    return numbers


def main():
    pack, key, out = map(pathlib.Path, sys.argv[1:])
    with zipfile.ZipFile(pack) as all_files:
        files = {name.removeprefix("Shiomi/"): all_files.read(name) for name in all_files.namelist()}
    # build.sh puts this number into the program. A version is only newer when its number is higher.
    builds = set(re.findall(rb"shiomi-build:(\d{12});", files["shiomi.exe"]))
    if len(builds) != 1:
        sys.exit("The program does not know its own number. Build it with packaging/windows/build.sh.")
    (out / "files").mkdir(parents=True, exist_ok=True)
    parts = []
    for name, content in files.items():
        total = hashlib.sha256(content).hexdigest()
        (out / "files" / total).write_bytes(zlib.compress(content, 9))
        parts.append({"name": name, "size": len(content), "sum": total})
    text = json.dumps({"build": int(builds.pop()), "files": parts}, indent=1).encode()
    (out / "latest").write_bytes(signed(text, key).hex().encode() + b"\n" + text)
    print(text.decode())


main()
