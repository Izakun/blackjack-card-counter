"""
Fabrique les images de référence des tests de card-vision, et note ce qu'y trouve la version Python.

Lancement (Python Windows, avec Pillow, numpy, opencv et onnxruntime) :
    python tools/make_fixtures.py <dossier de screen-live (Python)> <dossier de sortie>

Écrit, pour chaque scène, `<nom>.png` et `<nom>.json` : {"truth": [...], "python": [...]}.
"""
import json
import math
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONT = "C:/Windows/Fonts/arial.ttf"
SUITS = {"C": "♣", "D": "♦", "H": "♥", "S": "♠"}


def card_face(label, width, height):
    """Carte blanche aux coins arrondis, index en haut à gauche et en bas à droite."""
    rank, suit = label[:-1], label[-1]
    red = suit in "DH"
    ink = (200, 20, 30) if red else (20, 20, 20)
    face = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    d = ImageDraw.Draw(face)
    d.rounded_rectangle((0, 0, width - 1, height - 1), radius=width // 12, fill=(248, 248, 244), outline=(150, 150, 150))
    size = int(height * 0.16)
    font = ImageFont.truetype(FONT, size)
    corner = Image.new("RGBA", (int(size * 1.6), int(size * 2.3)), (0, 0, 0, 0))
    c = ImageDraw.Draw(corner)
    c.text((corner.width / 2, 0), rank, font=font, fill=ink, anchor="mt")
    c.text((corner.width / 2, size * 1.05), SUITS[suit], font=font, fill=ink, anchor="mt")
    margin = int(width * 0.04)
    face.alpha_composite(corner, (margin, margin))
    face.alpha_composite(corner.rotate(180), (width - corner.width - margin, height - corner.height - margin))
    big = ImageFont.truetype(FONT, int(height * 0.35))
    d.text((width / 2, height / 2), SUITS[suit], font=big, fill=ink, anchor="mm")
    return face


def scene(cards, size=(960, 620), seed=0):
    rng = random.Random(seed)
    img = Image.new("RGB", size, (22, 104, 56))
    for label, (x, y), width, angle in cards:
        face = card_face(label, width, int(width * 1.4)).rotate(angle, expand=True, resample=Image.BICUBIC)
        img.paste(face, (x - face.width // 2, y - face.height // 2), face)
    # Léger bruit, comme une vraie capture compressée.
    px = img.load()
    for _ in range(size[0] * size[1] // 40):
        x, y = rng.randrange(size[0]), rng.randrange(size[1])
        r, g, b = px[x, y]
        n = rng.randint(-6, 6)
        px[x, y] = (max(0, min(255, r + n)), max(0, min(255, g + n)), max(0, min(255, b + n)))
    return img


SCENES = {
    # Cartes droites, de taille moyenne : le cas facile.
    "straight": [("KH", (150, 200), 120, 0), ("5C", (320, 200), 120, 0), ("QS", (490, 200), 120, 0),
                 ("10D", (660, 200), 120, 0), ("AS", (830, 200), 120, 0)],
    # Cartes penchées et de tailles différentes.
    "mixed": [("7H", (180, 180), 140, 12), ("2C", (420, 170), 110, -20), ("JD", (650, 200), 130, 35),
              ("9S", (250, 450), 80, -8), ("4H", (430, 460), 70, 0), ("8C", (620, 450), 90, 170)],
}


def main():
    python_app, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    sys.path.insert(0, str(python_app))
    import cards_detector as cd
    detector = cd.CardDetector()
    for name, cards in SCENES.items():
        img = scene(cards)
        img.save(out / f"{name}.png")
        found = detector.detect(img, live=False)
        record = {
            "truth": sorted(label for label, *_ in cards),
            "python": [{"label": c.label.replace("10", "10"), "confidence": round(c.score, 3),
                        "x": round(c.x, 1), "y": round(c.y, 1)} for c in found],
        }
        (out / f"{name}.json").write_text(json.dumps(record, indent=2), encoding="utf-8")
        print(name, "vérité", record["truth"], "| python", sorted(c["label"] for c in record["python"]))


if __name__ == "__main__":
    main()
