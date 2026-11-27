"""Draws the app icon: assets/icon.ico (Windows, many sizes) and assets/icon.png.

    python assets/make_icon.py

Needs Pillow. Each size is drawn on its own, larger, then scaled down, so
small sizes stay crisp and can leave out detail.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SS = 4  # supersampling

TOP = (0x5E, 0x7F, 0xFA)     # background gradient, around the app's accent #4C6EF5
BOTTOM = (0x3A, 0x55, 0xDD)
PAGE = (0xFF, 0xFF, 0xFF)
FOLD = (0xC9, 0xD4, 0xFB)
INK = (0x3F, 0x5C, 0xE8)     # the "M"
LINES = (0xC4, 0xCB, 0xDA)   # text lines on the page


def font(px):
    for name in ("segoeuib.ttf", "arialbd.ttf", "DejaVuSans-Bold.ttf"):
        for base in (Path("C:/Windows/Fonts"), Path("/usr/share/fonts/truetype/dejavu"), Path("/Library/Fonts")):
            p = base / name
            if p.exists():
                return ImageFont.truetype(str(p), px)
    return ImageFont.load_default()


def draw(size):
    n = size * SS
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))

    # Rounded square with a top-to-bottom gradient.
    grad = Image.new("RGBA", (n, n))
    gd = ImageDraw.Draw(grad)
    for y in range(n):
        t = y / max(n - 1, 1)
        gd.line([(0, y), (n, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)) + (255,))
    mask = Image.new("L", (n, n), 0)
    inset = round(n * (0.0 if size <= 32 else 0.04))
    ImageDraw.Draw(mask).rounded_rectangle([inset, inset, n - 1 - inset, n - 1 - inset], radius=round(n * 0.22), fill=255)
    img.paste(grad, (0, 0), mask)

    d = ImageDraw.Draw(img)
    small = size <= 32

    # The page, with its top-right corner folded over.
    pw, ph = n * (0.58 if small else 0.54), n * (0.68 if small else 0.66)
    x0, y0 = (n - pw) / 2, (n - ph) / 2
    x1, y1 = x0 + pw, y0 + ph
    fold = pw * 0.30
    r = n * 0.035
    d.rounded_rectangle([x0, y0, x1, y1], radius=r, fill=PAGE)
    # Cut the corner back to the background colour, then draw the fold.
    corner_bg = tuple(round(a + (b - a) * (y0 / n)) for a, b in zip(TOP, BOTTOM))
    d.polygon([(x1 - fold, y0 - 1), (x1 + 1, y0 - 1), (x1 + 1, y0 + fold)], fill=corner_bg)
    d.polygon([(x1 - fold, y0), (x1, y0 + fold), (x1 - fold, y0 + fold)], fill=FOLD)

    # A bold "M" for Markdown.
    m_size = round(ph * (0.56 if small else 0.40))
    f = font(m_size)
    box = d.textbbox((0, 0), "M", font=f)
    mw, mh = box[2] - box[0], box[3] - box[1]
    mx = x0 + pw * (0.5 if small else 0.16) - (mw / 2 if small else 0) - box[0]
    my = y0 + ph * (0.5 if small else 0.16) - (mh / 2 if small else 0) - box[1]
    d.text((mx, my), "M", font=f, fill=INK)

    # Lines of text under it, on the larger sizes only.
    if not small:
        lh = max(ph * 0.055, SS)
        top = y0 + ph * 0.62
        for i, w in enumerate([0.68, 0.68, 0.44]):
            ly = top + i * lh * 2.1
            d.rounded_rectangle([x0 + pw * 0.16, ly, x0 + pw * (0.16 + w), ly + lh], radius=lh / 2, fill=LINES)

    return img.resize((size, size), Image.LANCZOS)


def main():
    images = {s: draw(s) for s in SIZES}
    big = images[256]
    big.save(HERE / "icon.ico", sizes=[(s, s) for s in SIZES], append_images=[images[s] for s in SIZES if s != 256])
    draw(512).save(HERE / "icon.png")
    print("wrote", HERE / "icon.ico", "and", HERE / "icon.png")


if __name__ == "__main__":
    main()
