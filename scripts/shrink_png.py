"""Shrinks the rendered mascots to 256 colours: python scripts/shrink_png.py (needs Pillow)."""

import pathlib

from PIL import Image

for path in (pathlib.Path(__file__).resolve().parent.parent / "app/src-tauri/mascots").glob("*.png"):
    image = Image.open(path).convert("RGBA")
    image.quantize(256, method=Image.Quantize.FASTOCTREE).save(path, optimize=True)
