"""The 3D view's environments: CC0 panoramas from Poly Haven, halved to 512 x 256 and lit anew, so
that each casts the light its preset is meant to on white paper facing every way (`CASTS`), and
written as Radiance .hdr files (flat RGBE) into the app's assets, with their sources in README.md
beside them.

A panorama is turned about its upright axis to the side its light suits best, then brightened and
tinted smoothly over the sphere (a gain with nine numbers a channel), its lamps and sun held to the
preset's brightest. The app's tests check the same numbers (crates/core/src/scene3d/light_tests.rs).

Run from the repo root: python tools/env/make_env.py [folder to keep the downloads in] (needs numpy
and the network).
"""
import io
import os
import sys
import urllib.request

import numpy as np

OUT = os.path.join("android", "app", "src", "main", "assets", "environments")
WIDTH = 512

# preset -> (Poly Haven id, its title, its authors)
PRESETS = [
    ("studio", "studio_small_09", "Studio Small 09", "Sergej Majboroda"),
    ("sunrise", "spruit_sunrise", "Spruit Sunrise", "Greg Zaal"),
    ("beach", "spiaggia_di_mondello", "Spiaggia di Mondello", "Andreas Mischok"),
    ("coast", "white_cliff_top", "White Cliff Top", "Greg Zaal, Rico Cilliers"),
    ("mountain", "alps_field", "Alps Field", "Andreas Mischok"),
    ("city", "canary_wharf", "Canary Wharf", "Andreas Mischok"),
    ("industrial", "empty_warehouse_01", "Empty Warehouse 01", "Sergej Majboroda"),
    ("auditorium", "dancing_hall", "Dancing Hall", "Sergej Majboroda"),
    ("daytime", "meadow_2", "Meadow 2", "Sergej Majboroda"),
    ("nightlife", "shanghai_bund", "Shanghai Bund", "Greg Zaal"),
    ("portside", "small_harbor_01", "Small Harbor 01", "Greg Zaal"),
]

# preset -> the light on white paper facing +x, -x, +y (up), -y, +z (the viewer) and -z, in linear
# RGB, how bright that is facing the cube's eight corners between them (+x +y +z, +x +y -z, +x -y +z,
# +x -y -z, then -x), and the brightest a lamp or the sun shows
CASTS = {
    "studio": ([(0.43, 0.43, 0.43), (0.54, 0.54, 0.54), (0.64, 0.64, 0.64),
         (0.45, 0.45, 0.45), (0.66, 0.66, 0.66), (0.54, 0.54, 0.54)],
         (0.57, 0.57, 0.45, 0.47, 0.71, 0.55, 0.59, 0.45), 4.5),
    "sunrise": ([(0.44, 0.37, 0.43), (0.30, 0.24, 0.34), (0.46, 0.42, 0.61),
         (0.10, 0.07, 0.08), (0.30, 0.27, 0.40), (0.32, 0.28, 0.35)],
         (0.46, 0.49, 0.22, 0.24, 0.41, 0.39, 0.18, 0.15), 1.0),
    "beach": ([(0.43, 0.36, 0.35), (0.31, 0.27, 0.31), (0.36, 0.35, 0.46),
         (0.17, 0.11, 0.10), (0.33, 0.29, 0.33), (0.31, 0.24, 0.26)],
         (0.41, 0.40, 0.25, 0.23, 0.36, 0.33, 0.22, 0.19), 1.0),
    "coast": ([(0.50, 0.42, 0.41), (0.36, 0.28, 0.24), (0.54, 0.54, 0.61),
         (0.39, 0.33, 0.31), (0.45, 0.35, 0.31), (0.42, 0.29, 0.23)],
         (0.58, 0.48, 0.34, 0.33, 0.41, 0.35, 0.30, 0.34), 2.4),
    "mountain": ([(0.21, 0.23, 0.32), (0.25, 0.27, 0.35), (0.15, 0.31, 0.54),
         (0.15, 0.08, 0.07), (0.24, 0.24, 0.33), (0.31, 0.31, 0.38)],
         (0.31, 0.33, 0.19, 0.19, 0.31, 0.38, 0.18, 0.23), 4.4),
    "city": ([(0.20, 0.27, 0.42), (0.22, 0.28, 0.41), (0.25, 0.36, 0.63),
         (0.08, 0.10, 0.15), (0.20, 0.25, 0.39), (0.25, 0.31, 0.44)],
         (0.36, 0.38, 0.20, 0.21, 0.36, 0.41, 0.18, 0.22), 1.0),
    "industrial": ([(0.37, 0.34, 0.28), (0.29, 0.31, 0.35), (0.19, 0.18, 0.17),
         (0.32, 0.31, 0.27), (0.31, 0.34, 0.39), (0.31, 0.27, 0.21)],
         (0.29, 0.24, 0.36, 0.30, 0.27, 0.24, 0.35, 0.31), 1.0),
    "auditorium": ([(0.09, 0.03, 0.08), (0.24, 0.02, 0.06), (0.02, 0.00, 0.01),
         (0.11, 0.02, 0.04), (0.19, 0.02, 0.04), (0.08, 0.03, 0.07)],
         (0.04, 0.03, 0.07, 0.05, 0.07, 0.06, 0.10, 0.08), 5.1),
    "daytime": ([(0.28, 0.32, 0.37), (0.29, 0.33, 0.43), (0.53, 0.60, 0.78),
         (0.13, 0.16, 0.23), (0.36, 0.39, 0.45), (0.29, 0.33, 0.43)],
         (0.49, 0.48, 0.24, 0.23, 0.54, 0.49, 0.25, 0.20), 1.0),
    "nightlife": ([(0.32, 0.21, 0.20), (0.17, 0.12, 0.17), (0.08, 0.15, 0.41),
         (0.19, 0.09, 0.02), (0.19, 0.12, 0.19), (0.20, 0.14, 0.15)],
         (0.24, 0.23, 0.17, 0.16, 0.17, 0.18, 0.11, 0.12), 7.2),
    "portside": ([(0.17, 0.18, 0.28), (0.08, 0.13, 0.23), (0.09, 0.20, 0.43),
         (0.07, 0.06, 0.07), (0.11, 0.12, 0.21), (0.12, 0.16, 0.26)],
         (0.23, 0.25, 0.12, 0.13, 0.18, 0.20, 0.10, 0.10), 3.6),
}


def read_hdr(data):
    f = io.BytesIO(data)
    if not f.readline().startswith(b"#?"):
        raise ValueError("not a Radiance file")
    while f.readline().strip():
        pass
    _, h, _, w = f.readline().split()
    h, w = int(h), int(w)
    out = np.zeros((h, w, 4), np.uint8)
    for y in range(h):
        head = f.read(4)
        if head[0] == 2 and head[1] == 2:
            for c in range(4):
                x = 0
                while x < w:
                    n = f.read(1)[0]
                    if n > 128:
                        out[y, x:x + n - 128, c] = f.read(1)[0]
                        x += n - 128
                    else:
                        out[y, x:x + n, c] = np.frombuffer(f.read(n), np.uint8)
                        x += n
        else:
            rest = f.read(w * 4 - 4)
            out[y] = np.frombuffer(head + rest, np.uint8).reshape(w, 4)
    e = out[..., 3].astype(np.int32)
    scale = np.where(e > 0, np.ldexp(1.0, e - 136), 0.0)
    return out[..., :3].astype(np.float64) * scale[..., None]


def write_hdr(rgb):
    h, w, _ = rgb.shape
    m = rgb.max(axis=2)
    mant, exp = np.frexp(m)
    scale = np.where(m > 1e-32, mant * 256.0 / np.maximum(m, 1e-32), 0.0)
    out = np.zeros((h, w, 4), np.uint8)
    out[..., :3] = np.clip(rgb * scale[..., None], 0, 255).astype(np.uint8)
    out[..., 3] = np.where(m > 1e-32, exp + 128, 0).astype(np.uint8)
    head = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y %d +X %d\n" % (h, w)
    return head + out.tobytes()


AXES = np.array([(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)], float)
# how much a slope over the sphere counts against the light it puts right
SLIGHT = 0.015
CORNERS = np.array([(x, y, z) for x in (1, -1) for y in (1, -1) for z in (1, -1)], float) / 3 ** 0.5
# the cosine lobe's bands, over pi
BANDS = np.array([1, 2 / 3, 2 / 3, 2 / 3, 0.25, 0.25, 0.25, 0.25, 0.25])


def basis(d):
    """The real spherical harmonics (bands 0 to 2) at the directions `d`, as the app has them."""
    x, y, z = d[..., 0], d[..., 1], d[..., 2]
    return np.stack([0.282095 + 0 * x, 0.488603 * y, 0.488603 * z, 0.488603 * x, 1.092548 * x * y, 1.092548 * y * z,
                     0.315392 * (3 * z * z - 1), 1.092548 * x * z, 0.546274 * (x * x - y * y)], -1)


def sphere(h, w):
    """The basis at each texel of an h x w panorama, and the texels' shares of the sphere."""
    th = (np.arange(h) + 0.5) / h * np.pi
    ph = ((np.arange(w) + 0.5) / w - 0.5) * 2 * np.pi
    t, p = np.meshgrid(th, ph, indexing="ij")
    d = np.stack([np.sin(t) * np.sin(p), np.cos(t), -np.sin(t) * np.cos(p)], -1)
    share = np.sin(t)
    return basis(d).reshape(-1, 9), (share * 4 * np.pi / share.sum()).reshape(-1)


def lit(rgb, tint, slope, most, b):
    """`rgb` (n x 3) brightened by `tint` (a channel each) and `slope` (over the sphere), held to
    `most`, and which texels weren't."""
    out = rgb * np.exp(np.clip((b[:, 1:] @ slope)[:, None] + tint, -12, 12))
    hold = np.minimum(1, most / np.maximum(out.max(axis=1), 1e-9))
    return out * hold[:, None], hold >= 1


def solve(rgb, tint, slope, casts, corners, most, steps):
    """Fits `tint` and `slope` until the panorama `rgb` casts the light of `casts`: its mean in each
    channel, and how bright it is each way as far as a slight slope makes it."""
    b, share = sphere(*rgb.shape[:2])
    rgb = rgb.reshape(-1, 3)
    onto = (basis(np.concatenate([AXES, CORNERS])) * BANDS) @ (b * share[:, None]).T
    bright = np.concatenate([casts.mean(axis=1), corners])
    for _ in range(steps):
        out, free = lit(rgb, tint, slope, most, b)
        got = onto @ out
        slopes = [(onto * (out[:, c] * free)) @ b for c in range(3)]
        rows, missing = [], []
        for c in range(3):
            rows.append(np.concatenate([np.eye(3)[c] * slopes[c][:6, 0].mean() / b[0, 0], slopes[c][:6, 1:].mean(axis=0)]) * 4)
            missing.append((casts[:, c].mean() - got[:6, c].mean()) * 4)
        for way in range(14):
            ways = [s[way] for s in slopes]
            rows.append(np.concatenate([[w[0] / b[0, 0] / 3 for w in ways], sum(w[1:] for w in ways) / 3]))
            missing.append(bright[way] - got[way].mean())
        for k in range(8):
            rows.append(np.eye(11)[3 + k] * SLIGHT)
            missing.append(-slope[k] * SLIGHT)
        for c in range(3):
            rows.append(np.eye(11)[c] * 1e-3)
            missing.append(0)
        step = np.clip(np.linalg.lstsq(np.array(rows), np.array(missing), rcond=None)[0] * 0.8, -1, 1)
        tint += step[:3]
        slope += step[3:]
    out, _ = lit(rgb, tint, slope, most, b)
    got = onto @ out
    return out, np.abs(casts.mean(axis=0) - got[:6].mean(axis=0)).max(), np.abs(bright - got.mean(axis=1)).max()


def relight(rgb, casts, corners, most):
    """The panorama `rgb` turned and lit so that it casts `casts`, and the most its mean and its
    light each way are off by."""
    if (casts == casts[:, :1]).all():
        rgb = np.repeat(rgb.mean(axis=2, keepdims=True), 3, axis=2)
    h, w, _ = rgb.shape
    rgb = rgb * (casts.mean() / np.median(rgb))
    small = halve(halve(rgb))
    best = None
    for turn in range(0, small.shape[1], 8):
        tint, slope = np.zeros(3), np.zeros(8)
        off = solve(np.roll(small, turn, axis=1), tint, slope, casts, corners, most, 25)[1:]
        change = sum(off) * 10 + np.sqrt((slope ** 2).sum())
        if best is None or change < best[0]:
            best = change, turn, tint, slope
    _, turn, tint, slope = best
    out, whole, ways = solve(np.roll(rgb, turn * 4, axis=1), tint, slope, casts, corners, most, 8)
    return out.reshape(h, w, 3), "mean by %.4f, each way by %.3f (slope %.2f)" % (whole, ways, np.sqrt((slope ** 2).sum()))


def halve(rgb):
    h, w, _ = rgb.shape
    return rgb.reshape(h // 2, 2, w // 2, 2, 3).mean(axis=(1, 3))


def main():
    os.makedirs(OUT, exist_ok=True)
    lines = [
        "# Environments",
        "",
        "Panoramas of light for the 3D view, halved to 512 x 256, turned, brightened and tinted so that",
        "each casts the light its preset is meant to, and stored as Radiance `.hdr` files by",
        "`tools/env/make_env.py`. Each is from Poly Haven (https://polyhaven.com), released under CC0",
        "(public domain).",
        "",
        "| File | Panorama | Authors |",
        "|---|---|---|",
    ]
    for preset, ident, title, authors in PRESETS:
        kept = os.path.join(sys.argv[1], ident + ".hdr") if len(sys.argv) > 1 else ""
        url = "https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/1k/%s_1k.hdr" % ident
        if kept and os.path.exists(kept):
            with open(kept, "rb") as f:
                data = f.read()
        else:
            data = urllib.request.urlopen(url, timeout=120).read()
            if kept:
                with open(kept, "wb") as f:
                    f.write(data)
        rgb = read_hdr(data)
        while rgb.shape[1] > WIDTH:
            rgb = halve(rgb)
        casts, corners, most = CASTS[preset]
        rgb, off = relight(rgb, np.array(casts, float), np.array(corners), most)
        with open(os.path.join(OUT, preset + ".hdr"), "wb") as f:
            f.write(write_hdr(rgb))
        lines.append("| %s.hdr | [%s](https://polyhaven.com/a/%s) | %s |" % (preset, title, ident, authors))
        print(preset, "off:", off, file=sys.stderr)
    with open(os.path.join(OUT, "README.md"), "w", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
