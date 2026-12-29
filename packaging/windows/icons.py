"""Makes the icons for Windows out of the drawings, and the pictures of our icon for menus on Linux that draw no drawings. Only needed when a drawing changes. Needs rsvg-convert and Pillow.

usage: python3 packaging/windows/icons.py
"""

import io
import pathlib
import struct
import subprocess

from PIL import Image

HOME = pathlib.Path(__file__).resolve().parents[2]
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]


def picture(drawing, size):
    """One size of it. Windows wants the small ones as plain dots, and takes the big ones packed."""
    packed = subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(drawing)], check=True, stdout=subprocess.PIPE
    ).stdout
    if size >= 64:
        return packed
    image = Image.open(io.BytesIO(packed)).convert("RGBA").transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    # Below the dots stands an old kind of mask, with whole words of 32 bits for each row. Nobody needs it.
    mask = bytes((size + 31) // 32 * 4 * size)
    dots = image.tobytes("raw", "BGRA")
    return struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, len(dots) + len(mask), 0, 0, 0, 0) + dots + mask


def icon(drawing, to):
    pictures = [picture(HOME / drawing, size) for size in SIZES]
    head, at = struct.pack("<HHH", 0, 1, len(SIZES)), 6 + 16 * len(SIZES)
    for size, data in zip(SIZES, pictures):
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at)
        at += len(data)
    (HOME / to).write_bytes(head + b"".join(pictures))
    print(to, at, "bytes")


icon("crates/shiomi/icons/io.github.shiorin.Shiomi.svg", "crates/shiomi/icons/shiomi.ico")
for size in [16, 22, 24, 32, 48, 64, 128, 256]:
    drawing = HOME / "crates/shiomi/icons/io.github.shiorin.Shiomi.svg"
    to = HOME / f"crates/shiomi/icons/linux/{size}.png"
    to.parent.mkdir(exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), str(drawing), "-o", str(to)], check=True)
icon("docs/icons/wave-engine.svg", "crates/windows/icon/shiocore.ico")
# The icon beside the clock has one colour: white for a dark bar, dark for a light one.
icon("docs/icons/tray-dark.svg", "crates/shiomi/icons/tray-white.ico")
icon("docs/icons/tray-light.svg", "crates/shiomi/icons/tray-dark.ico")
