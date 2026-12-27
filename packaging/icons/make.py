#!/usr/bin/env python3
"""Make the Windows and Mac icons from packaging/topplayer.svg. Needs rsvg-convert."""
import pathlib, re, struct, subprocess

here = pathlib.Path(__file__).resolve().parent
svg = (here.parent / "topplayer.svg").read_text()
mark = re.search(r'<g id="mark"[^>]*>(.*?)</g>', svg, re.S)[1]


def draw(size, tile, scale):
    """A tile `tile` wide in a 512 wide picture, with the mark `scale` times its own size."""
    edge, x, y = (512 - tile) / 2, 256 - 196 * scale, 256 - 146 * scale
    text = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect x="{edge}" y="{edge}" width="{tile}" height="{tile}" '
            f'rx="{tile * .2266}" fill="#17151f"/><g transform="translate({x} {y}) scale({scale})">{mark}</g></svg>')
    return subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size)], input=text.encode(), stdout=subprocess.PIPE, check=True).stdout


# Windows: up to the edge. The smallest ones get a larger mark, or nobody could tell what it is.
sizes = [16, 20, 24, 32, 40, 48, 64, 256]
pictures = [draw(s, 512, 1.18 if s <= 24 else 1.08 if s <= 32 else 1) for s in sizes]
at, table = 6 + 16 * len(sizes), b""
for size, png in zip(sizes, pictures):
    table += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), at)
    at += len(png)
(here / "topplayer.ico").write_bytes(struct.pack("<HHH", 0, 1, len(sizes)) + table + b"".join(pictures))

# Mac: its icons keep a margin of about a tenth.
kinds = {"icp4": 16, "icp5": 32, "ic11": 32, "ic12": 64, "ic07": 128, "ic13": 256, "ic08": 256, "ic14": 512, "ic09": 512, "ic10": 1024}
parts = b""
for kind, size in kinds.items():
    png = draw(size, 460 if size <= 32 else 412, 0.98 if size <= 32 else 0.81)
    parts += kind.encode() + struct.pack(">I", len(png) + 8) + png
(here / "topplayer.icns").write_bytes(b"icns" + struct.pack(">I", len(parts) + 8) + parts)
