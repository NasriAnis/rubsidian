#!/usr/bin/env python3
"""Draws the logo and exports it: python3 assets/logo/draw.py

Change the corners (V) or the facet colors here, not in the SVG. Needs rsvg-convert and Pillow.
"""
import io
import subprocess
from pathlib import Path

from PIL import Image

here = Path(__file__).resolve().parent
V=dict(A=(236,22),B=(398,104),C=(462,300),D=(338,490),E=(132,462),F=(50,288),G=(98,92),P=(222,160),Q=(346,236),R=(300,372),S=(160,344),T=(130,218))
facets=[("GAP","#fff0b8","#fbd768"),("ABQP","#fff6d0","#f8c94f"),("GPT","#fbd467","#eeb43c"),("BCQ","#e9a932","#cd8420"),
("CRQ","#c98320","#ab6516"),("CDR","#a05d17","#7c430e"),("DESR","#8a4c11","#66340a"),("EFS","#b06b18","#8c4e11"),
("FTS","#d29128","#b8741c"),("FGT","#f3c04a","#dc9c2d"),("PQR","#f5bd46","#d99128"),("PRS","#e3a231","#c47d1e"),("PST","#ffdc7a","#e8ac3a")]
o=['<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">','<defs>']
for i,(f,a,b) in enumerate(facets):
    o.append(f'<linearGradient id="f{i}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>')
o.append('</defs>')
pts=lambda f:" ".join("%d,%d"%V[c] for c in f)
for i,(f,a,b) in enumerate(facets):
    o.append(f'<polygon points="{pts(f)}" fill="url(#f{i})" stroke="url(#f{i})" stroke-width="3" stroke-linejoin="round"/>')
for l,w in (("GAB",.6),("TPQ",.75),("AP",.5),("BQ",.45)):
    o.append(f'<polyline points="{pts(l)}" fill="none" stroke="#fffbe6" stroke-opacity="{w}" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>')
o.append('</svg>')
(here / "rubsidian.svg").open("w").write("\n".join(o)+"\n")


def render(size):
    png = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), str(here / "rubsidian.svg")], check=True, capture_output=True)
    return Image.open(io.BytesIO(png.stdout)).convert("RGBA")


im = {n: render(n) for n in (16, 24, 32, 48, 64, 128, 256, 512, 1024)}
im[512].save(here / "rubsidian.png")
ico = [16, 24, 32, 48, 64, 128, 256]
im[256].save(here / "rubsidian.ico", sizes=[(n, n) for n in ico], append_images=[im[n] for n in ico[:-1]])
im[1024].save(here / "rubsidian.icns", append_images=[im[n] for n in (32, 64, 128, 256, 512)])
