#!/usr/bin/env python3
"""Turns the frames filmed by the `films_the_demo` test into assets/demo/demo.gif.

    mkdir /tmp/demo && DEMO=/tmp/demo cargo test --test ui films_the_demo
    python3 assets/demo/make.py /tmp/demo

Needs Pillow and ffmpeg.
"""
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

frames = Path(sys.argv[1])
root = Path(__file__).resolve().parents[2]
font = ImageFont.truetype(str(root / "assets/fonts/RubsidianSans-SemiBold.ttf"), 21)
BAR = 52

listing = []
for line in (frames / "frames.txt").read_text().splitlines():
    name, ms, caption = line.split("\t")
    shot = Image.open(frames / name).convert("RGB")
    out = Image.new("RGB", (shot.width, shot.height + BAR), "#e2a735")
    out.paste(shot, (0, 0))
    draw = ImageDraw.Draw(out)
    draw.text((out.width / 2, shot.height + BAR / 2), caption, font=font, fill="#1d1a18", anchor="mm")
    out.save(frames / f"c{name}")
    listing.append(f"file 'c{name}'\nduration {int(ms) / 1000}")
listing.append(listing[-1].split("\n")[0])
(frames / "list.txt").write_text("\n".join(listing))

subprocess.run(
    ["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-i", str(frames / "list.txt"), "-fps_mode", "vfr", "-filter_complex",
     "split[a][b];[a]palettegen=max_colors=160:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
     str(root / "assets/demo/demo.gif")],
    check=True,
)
