#!/usr/bin/env python3
"""Generate Foldmark surface icons (browser extension, VS Code, Obsidian).

Design: a paper sheet with a clothbound-green spine/fold and a rust
margin line -- same palette as the UI and packaging/windows/foldmark.ico.
Solid colours only. Requires Pillow (pip install pillow); run from repo root:
    python3 tools/make-icons.py
Outputs are committed so stores/users never need Pillow.
"""
import base64
import pathlib
from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAPER = (247, 242, 231, 255)
SHEET = (255, 253, 247, 255)
GREEN = (31, 92, 64, 255)
GREEN_DEEP = (23, 69, 47, 255)
RUST = (166, 75, 31, 255)
INK = (32, 28, 22, 255)
LINE = (92, 85, 70, 255)


def draw(size: int) -> Image.Image:
    """Draw at 4x then downscale for clean edges at small sizes."""
    s = size * 4
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    u = s / 100.0  # design units, viewBox 0 0 100 100 (matches icon.svg)
    # Rounded paper background (store icons look better opaque).
    d.rounded_rectangle([2 * u, 2 * u, 98 * u, 98 * u], radius=18 * u, fill=PAPER)
    # Sheet, offset right of the green spine.
    d.rounded_rectangle([22 * u, 14 * u, 84 * u, 86 * u], radius=4 * u,
                        fill=SHEET, outline=INK, width=max(1, round(2.5 * u)))
    # Clothbound green spine with a folded corner triangle.
    d.rectangle([22 * u, 14 * u, 36 * u, 86 * u], fill=GREEN)
    d.polygon([(84 * u, 14 * u), (68 * u, 14 * u), (84 * u, 30 * u)], fill=GREEN_DEEP)
    # Rust margin line.
    d.rectangle([44 * u, 22 * u, 47 * u, 78 * u], fill=RUST)
    # Text lines.
    for i, w in enumerate((30, 24, 28, 18)):
        y = (34 + i * 12) * u
        d.rounded_rectangle([52 * u, y, (52 + w) * u, y + 5 * u],
                            radius=2.5 * u, fill=LINE)
    return img.resize((size, size), Image.LANCZOS)


SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
  <rect x="2" y="2" width="96" height="96" rx="18" fill="#f7f2e7"/>
  <rect x="22" y="14" width="62" height="72" rx="4" fill="#fffdf7" stroke="#201c16" stroke-width="2.5"/>
  <rect x="22" y="14" width="14" height="72" fill="#1f5c40"/>
  <polygon points="84,14 68,14 84,30" fill="#17452f"/>
  <rect x="44" y="22" width="3" height="56" fill="#a64b1f"/>
  <g fill="#5c5546">
    <rect x="52" y="34" width="30" height="5" rx="2.5"/>
    <rect x="52" y="46" width="24" height="5" rx="2.5"/>
    <rect x="52" y="58" width="28" height="5" rx="2.5"/>
    <rect x="52" y="70" width="18" height="5" rx="2.5"/>
  </g>
</svg>
"""


def main() -> None:
    browser = ROOT / "integrations/browser/icons"
    browser.mkdir(parents=True, exist_ok=True)
    for size in (16, 32, 48, 128):
        draw(size).save(browser / f"icon-{size}.png")
    draw(256).save(ROOT / "integrations/vscode/icon.png")       # Marketplace >=128
    store = ROOT / "packaging/store-assets"
    store.mkdir(parents=True, exist_ok=True)
    draw(300).save(store / "icon-300.png")                      # Edge logo 300x300
    draw(256).save(ROOT / "integrations/obsidian-plugin/icon.png")
    (ROOT / "integrations/obsidian-plugin/icon.svg").write_text(SVG)
    # .b64 text copies: snapshot transport is UTF-8-only, so PNGs do
    # not reach GitHub; check-consistency.py restores/verifies them.
    for rel in ("integrations/browser/icons/icon-16.png",
                "integrations/browser/icons/icon-32.png",
                "integrations/browser/icons/icon-48.png",
                "integrations/browser/icons/icon-128.png",
                "integrations/vscode/icon.png",
                "integrations/obsidian-plugin/icon.png"):
        data = (ROOT / rel).read_bytes()
        encoded = base64.encodebytes(data).decode()
        (ROOT / (rel + ".b64")).write_text(encoded)
    print("icons written: browser 16/32/48/128, vscode icon.png, obsidian icon.png+icon.svg, store icon-300.png (+ .b64 copies)")


if __name__ == "__main__":
    main()
