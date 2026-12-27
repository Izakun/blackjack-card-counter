"""
Scènes de table de jeu fabriquées, dont on connaît chaque carte : banc d'essai de la reconnaissance en attendant
de vraies images de table.

Cartes standard (index dans deux coins, symboles du centre disposés comme dans les jeux du commerce, figures),
plusieurs styles de cartes et de tapis, caméra au-dessus de la table avec un peu de perspective, flou et
compression. Certaines cartes ont l'index masqué (tache, reflet) : seuls les symboles du centre les identifient.

Lancement (Python avec Pillow, numpy, opencv) :
    python tools/make_scenes.py <dossier de sortie> [graine]

Écrit `<scène>.png` et `<scène>.json` : {"cards": [{"label": "QS", "quad": [[x, y] ×4], "index_hidden": bool}]}.
"""
import json
import math
import random
import sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]
SUITS = "CDHS"
FONTS = ["arial.ttf", "arialbd.ttf", "georgia.ttf", "georgiab.ttf", "times.ttf", "timesbd.ttf", "verdanab.ttf",
         "tahomabd.ttf", "trebucbd.ttf", "calibrib.ttf", "constanb.ttf"]
FONT_DIR = "C:/Windows/Fonts/"

# Disposition des symboles (x, y) en fraction de la carte : la même dans les jeux standard.
L, C, R = 0.30, 0.50, 0.70
LAYOUTS = {
    "A": [(C, 0.5)],
    "2": [(C, 0.2), (C, 0.8)],
    "3": [(C, 0.2), (C, 0.5), (C, 0.8)],
    "4": [(L, 0.2), (R, 0.2), (L, 0.8), (R, 0.8)],
    "5": [(L, 0.2), (R, 0.2), (C, 0.5), (L, 0.8), (R, 0.8)],
    "6": [(L, 0.2), (R, 0.2), (L, 0.5), (R, 0.5), (L, 0.8), (R, 0.8)],
    "7": [(L, 0.2), (R, 0.2), (C, 0.35), (L, 0.5), (R, 0.5), (L, 0.8), (R, 0.8)],
    "8": [(L, 0.2), (R, 0.2), (C, 0.35), (L, 0.5), (R, 0.5), (C, 0.65), (L, 0.8), (R, 0.8)],
    "9": [(L, 0.2), (R, 0.2), (L, 0.4), (R, 0.4), (C, 0.5), (L, 0.6), (R, 0.6), (L, 0.8), (R, 0.8)],
    "10": [(L, 0.2), (R, 0.2), (C, 0.3), (L, 0.4), (R, 0.4), (L, 0.6), (R, 0.6), (C, 0.7), (L, 0.8), (R, 0.8)],
}
FELTS = {"vert": (24, 108, 58), "bleu": (28, 62, 132), "rouge": (128, 30, 36), "violet": (78, 48, 120)}

W, H = 250, 350  # carte dessinée en grand, puis réduite


def suit_mask(suit, size, rng):
    """Symbole en masque (0..255), dessiné en formes simples avec des proportions un peu variables."""
    s = size * 4
    img = Image.new("L", (s, s), 0)
    d = ImageDraw.Draw(img)
    c = s / 2
    k = rng.uniform(0.92, 1.08)
    if suit == "D":
        w = s * 0.36 * k
        d.polygon([(c, s * 0.02), (c + w, c), (c, s * 0.98), (c - w, c)], fill=255)
    elif suit == "H":
        r = s * 0.25 * k
        d.ellipse((c - 2 * r * 0.95, s * 0.12, c, s * 0.12 + 2 * r), fill=255)
        d.ellipse((c, s * 0.12, c + 2 * r * 0.95, s * 0.12 + 2 * r), fill=255)
        d.polygon([(c - 2 * r * 0.93, s * 0.12 + r * 1.2), (c + 2 * r * 0.93, s * 0.12 + r * 1.2), (c, s * 0.97)], fill=255)
    elif suit == "S":
        r = s * 0.24 * k
        d.polygon([(c, s * 0.02), (c + 2 * r * 0.95, s * 0.55), (c - 2 * r * 0.95, s * 0.55)], fill=255)
        d.ellipse((c - 2 * r * 0.95, s * 0.42, c, s * 0.42 + 2 * r * 0.85), fill=255)
        d.ellipse((c, s * 0.42, c + 2 * r * 0.95, s * 0.42 + 2 * r * 0.85), fill=255)
        d.polygon([(c, s * 0.55), (c + s * 0.14, s * 0.98), (c - s * 0.14, s * 0.98)], fill=255)
    else:
        r = s * 0.2 * k
        d.ellipse((c - r, s * 0.04, c + r, s * 0.04 + 2 * r), fill=255)
        d.ellipse((c - 2.1 * r, s * 0.36, c - 0.1 * r, s * 0.36 + 2 * r), fill=255)
        d.ellipse((c + 0.1 * r, s * 0.36, c + 2.1 * r, s * 0.36 + 2 * r), fill=255)
        d.ellipse((c - r * 0.6, s * 0.3, c + r * 0.6, s * 0.3 + r * 1.4), fill=255)
        d.polygon([(c, s * 0.5), (c + s * 0.14, s * 0.98), (c - s * 0.14, s * 0.98)], fill=255)
    return img.resize((size, size), Image.LANCZOS)


def card_face(label, style, rng, index_hidden=False):
    """Carte RGBA de W × H : papier, index dans deux coins, symboles du centre ou figure."""
    rank, suit = label[:-1], label[-1]
    red = suit in "DH"
    ink = style["red"] if red else style["black"]
    face = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(face)
    d.rounded_rectangle((0, 0, W - 1, H - 1), radius=style["radius"], fill=style["paper"], outline=(170, 170, 170, 255))

    def stamp(mask, x, y, flip=False):
        m = mask.rotate(180) if flip else mask
        layer = Image.new("RGBA", m.size, ink + (255,))
        face.paste(layer, (int(x - m.width / 2), int(y - m.height / 2)), m)

    # Index : hauteur et petit symbole, en haut à gauche et (retourné) en bas à droite.
    text = "10" if rank == "10" else rank
    size = style["index"]
    font = ImageFont.truetype(FONT_DIR + style["font"], size)
    # Le « 10 » est resserré pour tenir dans la colonne de l'index, comme sur les vraies cartes.
    if text == "10":
        font = ImageFont.truetype(FONT_DIR + style["font"], int(size * 0.8))
    corner = Image.new("RGBA", (int(size * 0.95), int(size * 1.9)), (0, 0, 0, 0))
    cd = ImageDraw.Draw(corner)
    cd.text((corner.width / 2, 0), text, font=font, fill=ink + (255,), anchor="mt")
    small = suit_mask(suit, int(size * 0.7), rng)
    corner.paste(Image.new("RGBA", small.size, ink + (255,)), (int(corner.width / 2 - small.width / 2), int(size * 1.08)), small)
    m = style["margin"]
    face.alpha_composite(corner, (m, m))
    face.alpha_composite(corner.rotate(180), (W - corner.width - m, H - corner.height - m))
    if index_hidden:
        # Tache ou reflet sur les deux index : la carte ne se lit plus que par le centre.
        for (x, y) in ((m + corner.width / 2, m + corner.height / 2), (W - m - corner.width / 2, H - m - corner.height / 2)):
            d.ellipse((x - corner.width * 0.75, y - corner.height * 0.6, x + corner.width * 0.75, y + corner.height * 0.6),
                      fill=style["paper"])

    if rank in LAYOUTS:
        size = int(W * (0.46 if rank == "A" else style["pip"]))
        mask = suit_mask(suit, size, rng)
        for (x, y) in LAYOUTS[rank]:
            stamp(mask, x * W, y * H, flip=y > 0.5)
    else:
        # Figure : cadre coloré et dessin abstrait, avec la lettre (jamais des symboles alignés).
        x0, y0, x1, y1 = W * 0.2, H * 0.14, W * 0.8, H * 0.86
        d.rectangle((x0, y0, x1, y1), outline=ink + (255,), width=3)
        colours = [(196, 40, 40), (40, 70, 170), (220, 180, 40), (30, 30, 30)]
        for i in range(10):
            cx, cy = rng.uniform(x0 + 10, x1 - 10), rng.uniform(y0 + 10, y1 - 10)
            r = rng.uniform(10, 28)
            d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=rng.choice(colours) + (255,))
        big = ImageFont.truetype(FONT_DIR + style["font"], 70)
        d.text((W / 2, H / 2), text, font=big, fill=ink + (255,), anchor="mm")
    return face


def random_style(rng):
    return {
        "font": rng.choice(FONTS),
        "index": rng.randint(28, 36),
        "margin": rng.randint(5, 9),
        "pip": rng.uniform(0.15, 0.2),
        "radius": rng.randint(10, 22),
        "paper": tuple(int(v) for v in np.array([rng.randint(238, 252)] * 3) - np.array([0, rng.randint(0, 6), rng.randint(0, 14)])),
        "red": (rng.randint(180, 220), rng.randint(20, 50), rng.randint(30, 55)),
        "black": (rng.randint(15, 40),) * 3,
    }


def felt(size, colour, rng):
    h, w = size[1], size[0]
    base = np.zeros((h, w, 3), np.float32) + np.array(colour, np.float32)
    noise = cv2.resize(rng_np(rng).normal(0, 8, (h // 8 + 1, w // 8 + 1, 3)).astype(np.float32), (w, h))
    vignette = 1 - 0.25 * ((np.linspace(-1, 1, w)[None, :] ** 2 + np.linspace(-1, 1, h)[:, None] ** 2) / 2)
    img = np.clip((base + noise) * vignette[..., None], 0, 255).astype(np.uint8)
    pil = Image.fromarray(img)
    d = ImageDraw.Draw(pil)
    font = ImageFont.truetype(FONT_DIR + "georgiab.ttf", int(h * 0.05))
    d.text((w / 2, h * 0.42), "BLACKJACK PAYS 3 TO 2", font=font, fill=(235, 225, 190), anchor="mm")
    d.arc((w * 0.1, h * -0.3, w * 0.9, h * 0.75), 20, 160, fill=(235, 225, 190), width=3)
    return pil


def rng_np(rng):
    return np.random.default_rng(rng.randint(0, 2**31))


def place(scene, face, center, width, angle, tilt):
    """Pose la carte : largeur `width` px, tournée de `angle` degrés, écrasée verticalement par `tilt` (perspective)."""
    w, h = width, width * H / W
    a = math.radians(angle)
    corners = np.array([[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]])
    rot = np.array([[math.cos(a), -math.sin(a)], [math.sin(a), math.cos(a)]])
    pts = corners @ rot.T
    # Perspective : la table fuit vers le haut (écrasement vertical, haut un peu plus étroit).
    pts[:, 1] *= tilt
    pts[:, 0] *= 1 + (pts[:, 1] / scene.height) * 0.25
    pts += np.array(center)
    src = np.float32([[0, 0], [W, 0], [W, H], [0, H]])
    M = cv2.getPerspectiveTransform(src, np.float32(pts))
    rgba = cv2.warpPerspective(np.asarray(face), M, scene.size, flags=cv2.INTER_AREA, borderValue=(0, 0, 0, 0))
    layer = Image.fromarray(rgba, "RGBA")
    # Ombre portée légère.
    shadow = Image.fromarray((rgba[..., 3] * 0.35).astype(np.uint8))
    scene.paste((0, 0, 0), (3, 4), shadow)
    scene.alpha_composite(layer)
    return pts.tolist()


def light(img, rng):
    """Éclairage de salle : teinte (chaude ou froide), dégradé de lumière, tache de reflet."""
    a = np.asarray(img.convert("RGB")).astype(np.float32)
    h, w = a.shape[:2]
    tint = np.array([rng.uniform(0.85, 1.12), rng.uniform(0.9, 1.05), rng.uniform(0.82, 1.15)], np.float32)
    gx, gy = rng.uniform(-0.35, 0.35), rng.uniform(-0.35, 0.35)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    gradient = 1 + gx * (xx / w - 0.5) + gy * (yy / h - 0.5)
    a = a * tint * gradient[..., None] * rng.uniform(0.75, 1.1)
    if rng.random() < 0.6:
        cx, cy, r = rng.uniform(0.2, 0.8) * w, rng.uniform(0.2, 0.8) * h, rng.uniform(0.12, 0.3) * w
        glare = np.exp(-((xx - cx) ** 2 + (yy - cy) ** 2) / (2 * r * r)) * rng.uniform(25, 70)
        a = a + glare[..., None]
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))


def degrade(img, rng, blur, scale, quality):
    a = np.asarray(light(img, rng)).astype(np.uint8)
    if scale < 1:
        h, w = a.shape[:2]
        a = cv2.resize(cv2.resize(a, (int(w * scale), int(h * scale)), interpolation=cv2.INTER_AREA), (w, h),
                       interpolation=cv2.INTER_LINEAR)
    if blur:
        a = cv2.GaussianBlur(a, (0, 0), blur)
    ok, enc = cv2.imencode(".jpg", a[..., ::-1], [cv2.IMWRITE_JPEG_QUALITY, quality])
    return Image.fromarray(cv2.imdecode(enc, cv2.IMREAD_COLOR)[..., ::-1])


def random_label(rng, used):
    while True:
        label = rng.choice(RANKS) + rng.choice(SUITS)
        if label not in used:
            used.add(label)
            return label


def table_scene(rng, name, felt_name, width, tilt, hidden_share, blur, scale, quality, fan):
    size = (1280, 720)
    scene = felt(size, FELTS[felt_name], rng).convert("RGBA")
    style = random_style(rng)
    used, cards = set(), []
    # Croupier : deux cartes côte à côte, en haut.
    for i in range(2):
        label = random_label(rng, used)
        hidden = rng.random() < hidden_share
        quad = place(scene, card_face(label, style, rng, hidden), (590 + i * width * 1.15, 150), width, rng.uniform(-4, 4), tilt)
        cards.append({"label": label, "quad": quad, "index_hidden": hidden})
    # Joueurs : en arc, une main de deux ou trois cartes chacune.
    for p in range(5):
        t = (p + 0.5) / 5
        cx, cy = 180 + t * 920, 430 + 140 * math.sin(math.pi * t)
        base = -30 + 60 * t
        n = rng.choice([2, 2, 3])
        for k in range(n):
            label = random_label(rng, used)
            hidden = rng.random() < hidden_share
            if fan:
                offset = (k * width * 0.28, -k * width * 0.18)
            else:
                offset = (k * width * 1.1, 0)
            centre = (cx + offset[0] - (n - 1) * width * 0.2, cy + offset[1])
            quad = place(scene, card_face(label, style, rng, hidden), centre, width, base + rng.uniform(-6, 6), tilt)
            cards.append({"label": label, "quad": quad, "index_hidden": hidden})
    img = degrade(scene, rng, blur, scale, quality)
    return img, cards


SCENES = [
    # nom, tapis, largeur de carte, perspective, part d'index masqués, flou, réduction, qualité JPEG, éventail
    ("vert_net", "vert", 90, 0.9, 0.0, 0.0, 1.0, 92, False),
    ("bleu_eventails", "bleu", 85, 0.85, 0.0, 0.4, 1.0, 85, True),
    ("rouge_index_masques", "rouge", 90, 0.9, 0.5, 0.3, 1.0, 88, False),
    ("violet_petit_flou", "violet", 62, 0.8, 0.0, 0.8, 0.6, 75, False),
    ("vert_eventails_masques", "vert", 80, 0.85, 0.4, 0.5, 0.8, 80, True),
]


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    for i, (name, *params) in enumerate(SCENES):
        rng = random.Random(seed * 100 + i)
        img, cards = table_scene(rng, name, *params)
        img.save(out / f"{name}.png")
        (out / f"{name}.json").write_text(json.dumps({"cards": cards}, indent=1), encoding="utf-8")
        hidden = sum(c["index_hidden"] for c in cards)
        print(f"{name}: {len(cards)} cartes, dont {hidden} à l'index masqué")


if __name__ == "__main__":
    main()
