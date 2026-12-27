"""
Cartes de table de casino en direct fabriquées, pour mesurer `card-vision/src/casino.rs` : les 52 cartes, dans des
polices qui ne sont pas celles des modèles, écrasées par la perspective, floues et compressées.

Lancement (Python avec Pillow) :
    python tools/make_casino.py <dossier> [hauteur des cartes en pixels]

Écrit `<police>.png` et `<police>.json` : {"cards": [{"label": "QS", "x": .., "y": .., "full": bool}]}.
"""
import io
import json
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

DIR = "/usr/share/fonts/"
FONTS = {"nimbus": "opentype/urw-base35/NimbusSans-Bold.otf", "cjk": "opentype/noto/NotoSansCJK-Bold.ttc"}
SUITS = {"C": "♣", "D": "♦", "H": "♥", "S": "♠"}
RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]
W, H = 400, 330  # carte telle que la caméra la voit : écrasée


def sign(text, font, colour, w, h):
    img = Image.new("L", (1200, 900), 0)
    ImageDraw.Draw(img).text((200, 100), text, fill=255, font=ImageFont.truetype(DIR + font, 400))
    mask = img.crop(img.getbbox()).resize((w, h), Image.LANCZOS)
    out = Image.new("RGBA", (w, h), colour + (0,))
    out.putalpha(mask)
    return out


def card(rank, suit, font):
    colour = (225, 15, 75) if suit in "DH" else (28, 25, 32)
    img = Image.new("RGBA", (W, H), (236, 230, 240, 255))
    r = sign(rank, font, colour, {"10": 135, "J": 80}.get(rank, 112), 88)
    s = sign(SUITS[suit], "opentype/noto/NotoSansCJK-Bold.ttc", colour, 116, 84)
    for turned in (False, True):
        img.alpha_composite(r, (85 - r.width // 2, 26))
        img.alpha_composite(s, (300 - s.width // 2, 28))
        img = img.rotate(180)
    d = ImageDraw.Draw(img)
    for y in range(140, 195, 14):
        d.rectangle([150, y, 250, y + 9], fill=(180, 178, 184, 255))
    return img


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    height = int(sys.argv[2]) if len(sys.argv) > 2 else 60
    for name, font in FONTS.items():
        rng = random.Random(7)
        deck = [(r, s) for r in RANKS for s in SUITS]
        rng.shuffle(deck)
        board = Image.new("RGB", (8 * 560, 7 * 480), (0, 178, 172))
        truth = []
        for i, (r, s) in enumerate(deck):
            x, y = 60 + i % 8 * 555, 60 + i // 8 * 475
            img = card(r, s, font)
            board.paste(img, (x, y))
            # Une carte sur trois est en partie couverte par un jeton de papier, en haut à droite ou à gauche.
            full = i % 3 != 0
            if not full:
                left = i % 2 * 190
                ImageDraw.Draw(board).rectangle([x + left, y - 20, x + left + 210, y + 125], fill=(236, 230, 240))
            truth.append({"label": r + s, "x": x + W / 2, "y": y + H / 2, "full": full})
        k = height / H
        small = board.resize((int(board.width * k), int(board.height * k)), Image.BOX).filter(ImageFilter.GaussianBlur(height / 90))
        buffer = io.BytesIO()
        small.save(buffer, "JPEG", quality=80)
        Image.open(buffer).save(out / f"{name}.png")
        for t in truth:
            t["x"], t["y"] = round(t["x"] * k, 1), round(t["y"] * k, 1)
        (out / f"{name}.json").write_text(json.dumps({"cards": truth}))


main()
