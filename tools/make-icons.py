#!/usr/bin/env python3
"""Generate Foldmark surface icons from the approved classic logo.

Source of truth: packaging/logo/foldmark-logo.svg (full lockup, vintage
letterpress seal + banner) and packaging/logo/foldmark-icon.svg (seal
only -- banner/wordmark are unreadable at icon sizes). Approved by
Abdullah 2026-12-20 ("classic3"). Palette: deep green #23483F,
burgundy #7A2E2E, antique gold #C9973F, cream #F7EDD3.

Requires cairosvg + Pillow (pip install cairosvg pillow); run from
repo root:  python3 tools/make-icons.py
Outputs are committed (plus .b64 text copies, because the repo
snapshot transport is UTF-8-only and binary PNG/ICO files do not
reach GitHub; tools/check-consistency.py restores/verifies them
byte-exact) so stores/users/CI never need the renderers.
"""
import base64
import io
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICON_SVG = ROOT / "packaging/logo/foldmark-icon.svg"

# Every binary icon that also gets a .b64 text copy.
B64_TARGETS = (
    "integrations/browser/icons/icon-16.png",
    "integrations/browser/icons/icon-32.png",
    "integrations/browser/icons/icon-48.png",
    "integrations/browser/icons/icon-128.png",
    "integrations/vscode/icon.png",
    "integrations/obsidian-plugin/icon.png",
    "packaging/store-assets/icon-300.png",
    "packaging/logo/foldmark-icon-512.png",
    "packaging/windows/foldmark.ico",
)


def render(size: int):
    """Render the seal SVG at `size` px (transparent corners)."""
    import cairosvg
    from PIL import Image

    png = cairosvg.svg2png(url=str(ICON_SVG),
                           output_width=size, output_height=size)
    return Image.open(io.BytesIO(png)).convert("RGBA")


def main() -> None:
    try:
        import cairosvg  # noqa: F401
        from PIL import Image  # noqa: F401
    except ImportError:
        sys.exit("make-icons.py needs cairosvg + Pillow: "
                 "pip install cairosvg pillow")
    if not ICON_SVG.is_file():
        sys.exit(f"missing logo source {ICON_SVG}")

    browser = ROOT / "integrations/browser/icons"
    browser.mkdir(parents=True, exist_ok=True)
    for size in (16, 32, 48, 128):
        render(size).save(browser / f"icon-{size}.png")
    render(256).save(ROOT / "integrations/vscode/icon.png")   # Marketplace >=128
    store = ROOT / "packaging/store-assets"
    store.mkdir(parents=True, exist_ok=True)
    render(300).save(store / "icon-300.png")                  # Edge logo 300x300
    render(256).save(ROOT / "integrations/obsidian-plugin/icon.png")
    (ROOT / "integrations/obsidian-plugin/icon.svg").write_text(
        ICON_SVG.read_text())
    render(512).save(ROOT / "packaging/logo/foldmark-icon-512.png")

    # Windows app/installer icon: multi-size ICO from the same seal.
    ico_sizes = [(16, 16), (24, 24), (32, 32), (48, 48),
                 (64, 64), (128, 128), (256, 256)]
    render(256).save(ROOT / "packaging/windows/foldmark.ico",
                     format="ICO", sizes=ico_sizes)

    # .b64 text copies (see module docstring).
    for rel in B64_TARGETS:
        data = (ROOT / rel).read_bytes()
        (ROOT / (rel + ".b64")).write_text(
            base64.encodebytes(data).decode())
    print("icons written: browser 16/32/48/128, vscode 256, obsidian "
          "256+svg, store 300, logo 512, windows ico "
          "16/24/32/48/64/128/256 (+ .b64 copies)")


if __name__ == "__main__":
    main()
