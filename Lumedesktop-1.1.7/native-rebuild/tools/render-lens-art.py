"""Generate Lens scenery, texture and weather resources using NumPy and Pillow.

Run with python tools/render-lens-art.py. No reference images or downloads.
"""
from math import cos, pi, sin
from pathlib import Path
import random

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "ui/assets"
WEATHER = ROOT / "platform/windows/weather/assets"
AA = Image.Resampling.LANCZOS


def grain(image, seed):
    data = np.asarray(image)
    noise = np.random.default_rng(seed).normal(0, 2.4, data.shape[:2])
    return Image.fromarray(np.clip(data + noise[:, :, None], 0, 255).astype("uint8"))


def scenery(dusk=False):
    """A pine-framed lake. Each ridge is a random walk on several length scales."""
    w, h = 2160, 1212
    cx, cy, r = (870, 413, 89) if dusk else (1224, 455, 92)
    rng = random.Random(104 if dusk else 41)
    sky = ([(38, 29, 85), (200, 97, 137), (255, 178, 116), (255, 225, 161)] if dusk else
           [(6, 28, 54), (37, 105, 123), (208, 205, 153), (255, 227, 153)])
    ridges = (["#c47684", "#985779", "#6a426e", "#483562", "#2f2752", "#191935"] if dusk else
              ["#889e8f", "#5b8988", "#396e76", "#1b4b5a", "#0c3243", "#071d2c"])
    y, x = np.ogrid[:h, :w]
    dist = np.hypot(x - cx, y - cy)
    halo = np.exp(-dist / 285) + 0.6 * np.exp(-abs(dist-r) / 45)
    values = [np.interp(y, [0, 350, 570, 690], c) for c in zip(*sky)]
    pixels = np.stack(values, axis=2) + halo[:, :, None] * [158, 89, 34]
    im = Image.fromarray(pixels.clip(0, 255).astype("uint8"))
    draw = ImageDraw.Draw(im)
    for _ in range(180):
        a, b = rng.randrange(w), rng.randrange(370)
        size = rng.choices([1, 2, 3], [15, 6, 1])[0]
        draw.ellipse((a-size, b-size, a+size, b+size), fill="#f9f6dc")
    draw.ellipse((cx-r, cy-r, cx+r, cy+r), fill="#fff9ce")

    def pine(a, foot, length, color):
        tip = foot - length
        draw.line((a, tip, a, foot), color, max(1, length//60))
        for t in range(1, 21):
            width = max(1, length * (t+1)**0.7 * rng.uniform(.012, .024))
            low = tip + int(length * (.04*t + .12))
            draw.polygon([(a, low-length*.17), (a-width, low), (a, low-width*.26),
                          (a+width*rng.uniform(.7, 1.2), low)], color)

    horizon = 751
    for layer, color in enumerate(ridges[:5]):
        height = 570 + 42*layer - np.abs(np.arange(w) - cx) * (.21 + .01*layer)
        for step, scale in [(260, 91), (86, 23), (29, 10), (7, 5), (2, 2)]:
            knots = np.arange(0, w+step, step)
            height += np.interp(np.arange(w), knots, [rng.uniform(-scale, scale) for _ in knots])
        height = height.clip(0, horizon).astype(int)
        draw.polygon([(0, horizon), *enumerate(height.tolist()), (w, horizon)], color)
        if layer >= 2:
            for a in range(0, w, layer):
                pine(a, int(height[a])+5, rng.randint(8, 18*layer), color)
        mist = Image.linear_gradient("L").resize((w, h)).point(
            lambda v: int(80 * max(0, min(1, (v*h/255-510)/270))))
        im.paste("#ffbfaa" if dusk else "#b9ede2", (0, 0, w, h), mist)

    # Ripple the reflection in narrow bands and let the sun catch their tips.
    data = np.array(im)
    for row in range(horizon, h):
        sample = horizon - 1 - int((row-horizon)*.91) - rng.randrange(11)
        shift = int(rng.gauss(0, 3 + (row-horizon)*.055))
        data[row] = np.roll(data[sample], shift, axis=0) * (.94 - (row-horizon)/1250)
    im = Image.fromarray(data)
    draw = ImageDraw.Draw(im)
    for _ in range(1050):
        b = rng.randrange(horizon, h)
        a = int(rng.gauss(cx, 11 + (b-horizon)*.27))
        draw.line((a, b, a+rng.randint(2, 48), b), rng.choice(["#ffdda2", "#fff6c0", "#ffbc6f"]), 2)

    for side in [-1, 1]:
        for i in range(2):
            reach = rng.randrange(700, 960) - i*245
            edge = 0 if side==1 else w
            points = []
            for dx in range(0, reach, 6):
                b = int(horizon + 50 + i*215 - (1-dx/reach)**1.35 * 228 + 11*sin(dx/72))
                points.append((edge+side*dx, b-12))
                pine(edge+side*dx, b, int((1-dx/reach)**1.4 * rng.uniform(120, 330+i*300))+9, ridges[4+i])
            shore = []
            for dx in range(reach, -1, -3):
                b = horizon + 40 + i*214 + (reach-dx)*(.09 + i*.13) + 2*sin(dx/41)
                shore.append((edge+side*dx, int(b)+rng.randrange(6)))
            draw.polygon([*points, *shore], ridges[4+i])
            for a, b in shore:
                depth = (1 - abs(edge-a)/reach) * 66 * (1+i)
                for _ in range(4):
                    row = b + int(depth * rng.random()**2)
                    draw.line((a-12, row, a+rng.randrange(24), row), ridges[4+i], 2)
    for dx, dy, size in [(-292, -103, 21), (-199, -120, 11), (-241, -63, 14), (-321, -74, 10)]:
        a, b = cx+dx, cy+dy
        draw.line((a-size, b-size*.4, a-size*.4, b-size*.32, a, b,
                   a+size*.45, b-size*.63, a+size, b-size*.78), ridges[-1], 3)
    return grain(im, 2)


def texture():
    y, x = np.ogrid[:320, :3584]
    arc = y/316 + .35 * np.sin(x/500) - x/4700
    sheen = 9 + 12*np.exp(-arc**2/.09) + 6*np.cos(arc*13+x/340)
    return grain(Image.fromarray(np.stack([sheen+1, sheen+3, sheen+7], 2).astype("uint8")), 11)


def weather(kind):
    # Draw on a larger canvas so rounded geometry survives 16–32 px rendering.
    icon = Image.new("RGBA", (1024, 1024))
    draw = ImageDraw.Draw(icon)
    ice = "#c4e5ff"

    def circle(x, y, r, color):
        draw.ellipse((x-r, y-r, x+r, y+r), color)

    def bar(x, y, xx, yy, w, color):
        draw.line((x, y, xx, yy), color, w)
        for a, b in ((x, y), (xx, yy)):
            circle(a, b, w/2, color)

    if kind in {"sun", "partly-cloudy"}:
        x, y, r = (512, 512, 247) if kind == "sun" else (369, 364, 180)
        for a in range(8):
            dx, dy = r*cos(pi*a/4), r*sin(pi*a/4)
            bar(x+1.34*dx, y+1.34*dy, x+1.72*dx, y+1.72*dy, r//3, "#ffbf38")
        circle(x, y, r, "#ff9b26")
        circle(x, y-18, r-8, "#ffda52")
    elif kind == "moon":
        circle(466, 547, 402, "#ffcf62")
        circle(677, 350, 356, (0, 0, 0, 0))
        for x, y, r in [(770, 220, 159), (550, 442, 70), (883, 541, 65)]:
            draw.polygon([(x+r*k, y+r*j) for k,j in
                          [(0,-1),(.25,-.25),(1,0),(.25,.25),(0,1),(-.25,.25),(-1,0),(-.25,-.25)]], ice)
    if kind not in {"sun", "moon"}:
        y = {"partly-cloudy": 846, "cloud": 802}.get(kind, 621)
        cloud = Image.new("L", icon.size)
        shape = ImageDraw.Draw(cloud)
        shape.rounded_rectangle((73, y-350, 951, y), 175, 255)
        shape.ellipse((236, y-557, 777, y-16), 255)
        shade = Image.linear_gradient("L").resize(icon.size).point(
            lambda b: int(max(0, min(255, (b*4-y+535)*.48))))
        color = Image.composite(Image.new("RGBA", icon.size, "#7299d3" if kind=="thunder" else "#9fcaf7"),
                                Image.new("RGBA", icon.size, "#ffffff"), shade)
        icon.paste(color, mask=cloud)
    if kind == "fog":
        bar(140, 748, 884, 748, 82, ice)
        bar(268, 912, 756, 912, 82, "#8cbae8")
    if kind == "rain":
        for x in (344, 564, 784):
            bar(x, 726, x-97, 919, 92, "#4cbeff")
    if kind == "snow":
        for x, y in [(291, 746),(509, 746),(727, 746),(400, 910),(618, 910)]:
            circle(x, y, 61, ice)
    if kind == "thunder":
        draw.polygon([(502,449),(720,449),(570,660),(724,660),(356,987),(448,743),(305,743)], "#ffce46")
    return icon.resize((256, 256), AA)


if __name__ == "__main__":
    forest = scenery()
    forest.save(UI / "island-preview/forest.jpg", quality=93)
    forest.resize((1920, 1078), AA).save(UI / "music/forest.webp", quality=91)
    forest.crop((734, 180, 1534, 980)).resize((64, 64), AA).convert("RGBA").save(UI / "island-preview/cover.png")
    scenery(True).crop((0, 92, 2160, 1118)).resize((1600, 760), AA).save(UI / "moments/cover.jpg", quality=93)
    texture().save(UI / "black-texture.webp", quality=88)
    for name in ("sun", "moon", "partly-cloudy", "cloud", "fog", "rain", "snow", "thunder"):
        weather(name).save(WEATHER / f"{name}.png", optimize=True)
