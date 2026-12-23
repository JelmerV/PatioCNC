#!/usr/bin/env python3
"""The thumbnail of a gallery project (website/gallery/<id>.png, 765 x 420): the finished cut in the 3D preview, light theme,
without panels, toolpaths, check markers or the step highlight, cropped to the board with a margin (Linux; needs xvfb, imagemagick, python3-pil).
  scripts/gallery-thumb.py name-plate oval-sign      # rewrites those thumbnails
Needs a debug build (cargo build -p patiocnc-gui). Uses its own virtual screen (SHOT_DISPLAY, default :97).
"""
import os, subprocess, sys, tempfile
from PIL import Image, ImageChops

HERE = os.path.dirname(os.path.abspath(__file__))
GALLERY = os.path.join(os.path.dirname(HERE), "website", "gallery")


def crop(src, dst):
    im = Image.open(src).convert("RGB")
    # Leave out the window chrome, the step label, the view cube and the stock/plug tabs at the foot of the preview.
    im = im.crop((2, 130, 1740, 870))
    edge = im.crop((5, 0, 6, im.height)).resize(im.size)  # the background, row by row (a gradient)
    mask = ImageChops.difference(im, edge).convert("L").point(lambda v: 255 if v > 30 else 0)
    l, t, r, b = mask.getbbox()
    cx, cy, w, h = (l + r) / 2, (t + b) / 2, (r - l) * 1.2, (b - t) * 1.2
    ar = 765 / 420
    if w / h < ar:
        w = h * ar
    else:
        h = w / ar
    im.crop((int(cx - w / 2), int(cy - h / 2), int(cx + w / 2), int(cy + h / 2))).resize((765, 420), Image.LANCZOS).save(dst)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    env = dict(os.environ, SHOT_DISPLAY=os.environ.get("SHOT_DISPLAY", ":97"))
    for gid in sys.argv[1:]:
        with tempfile.TemporaryDirectory() as tmp:
            raw = os.path.join(tmp, "raw.png")
            subprocess.run(["sh", os.path.join(HERE, "shot.sh"), "-t", "light", "-w", "1920x1050", "-s", "12",
                            "-e", "PATIOCNC_STEP=export", "-e", "PATIOCNC_PLAY=1.0",
                            "-e", "PATIOCNC_HIDE=left,right,machine,toolpaths,step,checks",
                            "-o", raw, os.path.join(GALLERY, gid + ".project.json")], check=True, env=env)
            crop(raw, os.path.join(GALLERY, gid + ".png"))
            print(os.path.join(GALLERY, gid + ".png"))


if __name__ == "__main__":
    main()
