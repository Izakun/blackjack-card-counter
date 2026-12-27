"""
Modèles des 13 hauteurs et des 4 couleurs pour `card-vision/src/casino.rs`.

Chaque signe est dessiné avec une vingtaine de polices libres et variées (bâton, à empattements, machine à écrire,
étroites, géométriques), recadré au plus près et ramené à 24 × 24 niveaux de gris : l'index d'un jeu inconnu
ressemble presque toujours à l'une d'elles. Un dessin quasi identique à un précédent n'est pas gardé.

Le fichier contient, pour chaque dessin, le numéro du signe (A 2 … 10 J Q K, puis ♣ ♦ ♥ ♠ et 0) et ses 576 octets.
La première police donne les 18 signes dans l'ordre : les tests s'en servent pour dessiner des cartes.

Lancement (Python avec Pillow, polices Liberation, DejaVu, Noto, Quicksand, URW base35 et Courier 10 Pitch) :
    python tools/make_glyphs.py crates/card-vision/models/glyphs.bin
"""
import sys
from math import sqrt
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

SIDE = 24
DIR = "/usr/share/fonts/"
URW = "opentype/urw-base35/"
# Police des hauteurs, et épaisseur ajoutée au trait (les polices de machine à écrire sont maigres).
RANK_FONTS = [
    ("truetype/liberation/LiberationSans-Bold.ttf", 0),
    ("truetype/dejavu/DejaVuSans-Bold.ttf", 0),
    ("truetype/noto/NotoSans-Bold.ttf", 0),
    ("truetype/dejavu/DejaVuSerif-Bold.ttf", 0),
    ("truetype/dejavu/DejaVuSansMono-Bold.ttf", 0),
    ("truetype/liberation/LiberationMono-Bold.ttf", 0),
    ("truetype/noto/NotoSerif-Bold.ttf", 0),
    ("truetype/quicksand/Quicksand-Bold.ttf", 0),
    (URW + "NimbusSansNarrow-Bold.otf", 0),
    (URW + "NimbusRoman-Bold.otf", 0),
    (URW + "C059-Bold.otf", 0),
    (URW + "C059-Bold.otf", 8),
    (URW + "P052-Bold.otf", 0),
    (URW + "URWBookman-Demi.otf", 0),
    (URW + "URWBookman-Demi.otf", 8),
    (URW + "URWGothic-Demi.otf", 0),
    (URW + "NimbusMonoPS-Bold.otf", 0),
    (URW + "NimbusMonoPS-Bold.otf", 10),
    (URW + "NimbusMonoPS-Bold.otf", 18),
    ("X11/Type1/c0583bt_.pfb", 0),
    ("X11/Type1/c0583bt_.pfb", 8),
]
SUIT_FONTS = [
    "truetype/dejavu/DejaVuSans.ttf",
    "truetype/dejavu/DejaVuSans-Bold.ttf",
    "truetype/noto/NotoSansSymbols2-Regular.ttf",
]
RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]
SUITS = "♣♦♥♠"
# Un « 0 » seul est un 10 mal découpé : il a son modèle pour ne pas passer pour un 9 ou une dame.
ZERO = len(RANKS) + len(SUITS)
# Corrélation à partir de laquelle deux dessins sont le même.
SAME = 0.97


def glyph(text, font, stroke=0):
    img = Image.new("L", (1100, 700), 0)
    font = ImageFont.truetype(DIR + font, 300)
    ImageDraw.Draw(img).text((150, 80), text, fill=255, font=font, stroke_width=stroke)
    return img.crop(img.getbbox()).resize((SIDE, SIDE), Image.BOX).tobytes()


def likeness(a, b):
    ma, mb = sum(a) / len(a), sum(b) / len(b)
    a, b = [x - ma for x in a], [x - mb for x in b]
    return sum(x * y for x, y in zip(a, b)) / sqrt(sum(x * x for x in a) * sum(y * y for y in b))


def casino_queen():
    """Dame des jeux de casino en direct : un rond large, la queue courte et rentrée."""
    img = Image.new("L", (400, 400), 0)
    d = ImageDraw.Draw(img)
    d.ellipse([0, 0, 399, 399], fill=255)
    d.ellipse([100, 80, 310, 335], fill=0)
    d.polygon([(200, 235), (270, 215), (385, 399), (290, 399)], fill=255)
    return img.resize((SIDE, SIDE), Image.BOX).tobytes()


def casino_king():
    """Roi des mêmes jeux : une barre, et un « < » qui la touche à peine."""
    img = Image.new("L", (400, 400), 0)
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, 115, 399], fill=255)
    d.polygon([(290, 0), (399, 0), (255, 200), (399, 399), (290, 399), (155, 200)], fill=255)
    return img.resize((SIDE, SIDE), Image.BOX).tobytes()


def casino_black(spade):
    """Pique ou trèfle des mêmes jeux : le pied est fin, évasé en bas, presque détaché."""
    img = Image.new("L", (400, 400), 0)
    d = ImageDraw.Draw(img)
    if spade:
        d.polygon([(200, 0), (12, 215), (388, 215)], fill=255)
        for x in (0, 199):
            d.ellipse([x, 165, x + 200, 300], fill=255)
    else:
        d.ellipse([110, 0, 290, 190], fill=255)
        for x in (0, 219):
            d.ellipse([x, 135, x + 180, 305], fill=255)
        d.rectangle([150, 130, 250, 260], fill=255)
    d.polygon([(185, 250), (215, 250), (225, 340), (265, 399), (135, 399), (175, 340)], fill=255)
    return img.resize((SIDE, SIDE), Image.BOX).tobytes()


drawings = []
for n, (font, stroke) in enumerate(RANK_FONTS):
    drawings += [(sign, glyph(text, font, stroke)) for sign, text in enumerate(RANKS)]
    if n < len(SUIT_FONTS):
        drawings += [(len(RANKS) + i, glyph(text, SUIT_FONTS[n])) for i, text in enumerate(SUITS)]
    drawings.append((ZERO, glyph("0", font, stroke)))
drawings += [
    (RANKS.index("Q"), casino_queen()),
    (RANKS.index("K"), casino_king()),
    (len(RANKS), casino_black(spade=False)),
    (len(RANKS) + 3, casino_black(spade=True)),
]
kept = []
for sign, drawing in drawings:
    if all(s != sign or likeness(d, drawing) < SAME for s, d in kept):
        kept.append((sign, drawing))
Path(sys.argv[1]).write_bytes(b"".join(bytes([sign]) + drawing for sign, drawing in kept))
print(len(kept), "dessins")
