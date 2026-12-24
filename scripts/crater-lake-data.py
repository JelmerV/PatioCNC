#!/usr/bin/env python3
"""The heights of the gallery's landscape relief: Crater Lake, Oregon, 12.8 x 12.8 km, as examples/projects/crater-lake.hm
(400 x 400 heights of 16 bits, little-endian, row by row from the south west).
The elevation is the U.S. Geological Survey's 3D Elevation Program (public domain), read from the Terrain Tiles on AWS
(https://registry.opendata.aws/terrain-tiles/). The lake is a flat surface in it; here it is sunk 3 mm in the relief,
to be filled with resin. It is not the shape of the lake's bed.
  pip install numpy pillow && scripts/crater-lake-data.py
"""
import io, math, os, urllib.request
import numpy as np
from PIL import Image

LAT, LON, SIDE, N, ZOOM = 42.941, -122.108, 12800.0, 400, 13  # the middle of the lake, the side in metres, cells, tile level
LAKE, SCALE, SUNK = 1882.0, 80000 / 1.5, 3.0  # the lake's surface in metres, 1 : SCALE upwards (1.5 times that along the ground), mm
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "examples", "projects", "crater-lake.hm")


def tile(x, y):
    url = f"https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{ZOOM}/{x}/{y}.png"
    with urllib.request.urlopen(url) as r:
        a = np.asarray(Image.open(io.BytesIO(r.read())).convert("RGB")).astype(float)
    return a[..., 0] * 256 + a[..., 1] + a[..., 2] / 256 - 32768


n = 2**ZOOM * 256  # pixels round the world
px = (LON + 180) / 360 * n
py = (1 - math.asinh(math.tan(math.radians(LAT))) / math.pi) / 2 * n
half = SIDE / 2 / (2 * math.pi * 6378137 * math.cos(math.radians(LAT)) / n)
x0, y0 = int((px - half) // 256), int((py - half) // 256)
land = np.block([[tile(x, y) for x in range(x0, int((px + half) // 256) + 1)] for y in range(y0, int((py + half) // 256) + 1)])

# the mean height of each cell, from the south west
k = 4
at = lambda c, o: c - o * 256 + (np.arange(N * k) + 0.5) / (N * k) * 2 * half - half
X, Y = np.meshgrid(at(px, x0), at(py, y0)[::-1])
i, j = np.floor(X - 0.5).astype(int), np.floor(Y - 0.5).astype(int)
fx, fy = X - 0.5 - i, Y - 0.5 - j
fine = (land[j, i] * (1 - fx) + land[j, i + 1] * fx) * (1 - fy) + (land[j + 1, i] * (1 - fx) + land[j + 1, i + 1] * fx) * fy
# the slopes outside the crater pass the lake's height too, further out
water = (np.abs(fine - LAKE) < 0.6) & (np.hypot(X - px + x0 * 256, Y - py + y0 * 256) < 0.84 * half)
fine = np.where(water, LAKE - SUNK * SCALE / 1000, fine)
h = fine.reshape(N, k, N, k).mean((1, 3))
lo, hi = h.min(), h.max()
print(f"{lo:.0f} to {hi:.0f} m: {(hi - lo) / SCALE * 1000:.2f} mm high at 1 : {SCALE:.0f}, lake {water.mean():.1%}")
with open(OUT, "wb") as f:
    f.write(np.round((h - lo) / (hi - lo) * 65535).astype("<u2").tobytes())
