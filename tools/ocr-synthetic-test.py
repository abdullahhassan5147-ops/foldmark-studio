#!/usr/bin/env python3
"""Synthetic OCR gate: generate English/Urdu/math/table images locally
(no private images), OCR them exactly as Foldmark does
(`tesseract stdin stdout --psm 6 -l eng+urd [--tessdata-dir DIR]`),
and report chars / token recall / char similarity / time per image.

Usage:
  python3 tools/ocr-synthetic-test.py [--tesseract PATH]
      [--tessdata-dir DIR] [--wine] [--keep DIR]

--wine runs a Windows tesseract.exe under Wine (stdin is piped the
same way; WINEDEBUG is silenced). Exit 1 if English or Urdu token
recall drops below --min-recall (default 0.5) or OCR returns nothing.
Math/table are reported, not gated: tesseract eng+urd is not a math
OCR engine and table structure is not preserved by --psm 6; the
numbers exist so nobody claims otherwise.
"""
import argparse, difflib, io, os, re, subprocess, sys, tempfile, time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONTS = {
    "sans": ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
             "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"],
    "mono": ["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"],
    "urdu": ["/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf",
             "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf"],
}

CASES = [
    ("english", "sans", 40, False, [
        "Foldmark prepares documents for AI chats.",
        "It indexes folders locally and never uploads files.",
        "Search returns cited passages with page numbers.",
        "The quick brown fox jumps over the lazy dog 12345.",
    ]),
    ("urdu", "urdu", 44, True, [
        "یہ ایک آزمائشی دستاویز ہے۔",
        "علم حاصل کرنا ہر طالب علم کا حق ہے۔",
        "کتابیں پڑھنے سے ذہن روشن ہوتا ہے۔",
        "محنت کامیابی کی کنجی ہے۔",
    ]),
    ("math", "sans", 40, False, [
        "f(x) = x^2 + 3x - 5",
        "integral from 0 to 1 of x dx = 1/2",
        "a^2 + b^2 = c^2",
        "limit as x approaches 0 of sin(x)/x = 1",
    ]),
    ("table", "mono", 36, False, [
        "Subject      Marks   Grade",
        "Calculus       92      A",
        "Physics        85      B",
        "Chemistry      78      C",
        "English        88      B",
    ]),
]


def font(kind, size):
    for p in FONTS[kind]:
        if Path(p).is_file():
            return ImageFont.truetype(p, size)
    sys.exit(f"no font found for {kind}: {FONTS[kind]}")


def render(kind, size, rtl, lines):
    f = font(kind, size)
    pad, lh = 40, int(size * 1.7)
    probe = ImageDraw.Draw(Image.new("RGB", (10, 10), "white"))
    w = max(probe.textlength(t, font=f) for t in lines)
    img = Image.new("RGB", (int(w) + 2 * pad, lh * len(lines) + 2 * pad), "white")
    d = ImageDraw.Draw(img)
    for i, t in enumerate(lines):
        x = img.width - pad if rtl else pad
        d.text((x, pad + i * lh), t, font=f, fill="black",
               anchor="ra" if rtl else "la",
               direction="rtl" if rtl else None,
               language="ur" if rtl else None)
    buf = io.BytesIO()
    img.save(buf, "PNG")
    return buf.getvalue()


def tokens(s):
    return re.findall(r"[^\W_]+", s.lower(), flags=re.UNICODE)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tesseract", default="tesseract")
    ap.add_argument("--tessdata-dir")
    ap.add_argument("--wine", action="store_true")
    ap.add_argument("--keep", help="directory to keep generated PNGs in")
    ap.add_argument("--min-recall", type=float, default=0.5)
    a = ap.parse_args()

    cmd = (["wine"] if a.wine else []) + [a.tesseract,
           "stdin", "stdout", "--psm", "6", "-l", "eng+urd"]
    if a.tessdata_dir:
        cmd += ["--tessdata-dir", a.tessdata_dir]
    env = {**os.environ, "WINEDEBUG": "-all",
           # Mirror Foldmark: tesseract OpenMP spin-waits on
           # contended/low-core machines without this.
           "OMP_THREAD_LIMIT": os.environ.get("OMP_THREAD_LIMIT", "1")}
    keep = Path(a.keep) if a.keep else Path(tempfile.mkdtemp(prefix="fm-ocr-"))
    keep.mkdir(parents=True, exist_ok=True)
    print(f"cmd: {' '.join(cmd)}  images: {keep}")
    fail = False
    for name, kind, size, rtl, lines in CASES:
        png = render(kind, size, rtl, lines)
        (keep / f"{name}.png").write_bytes(png)
        truth = "\n".join(lines)
        times, out = [], ""
        for _ in range(3):
            t0 = time.perf_counter()
            r = subprocess.run(cmd, input=png, capture_output=True, env=env)
            times.append((time.perf_counter() - t0) * 1000)
            out = r.stdout.decode("utf-8", "replace").strip()
            if r.returncode != 0:
                print(f"{name}: tesseract rc={r.returncode} "
                      f"{r.stderr.decode('utf-8','replace')[:300]}")
                fail = True
                break
        tt, ot = tokens(truth), set(tokens(out))
        recall = sum(1 for t in tt if t in ot) / max(len(tt), 1)
        sim = difflib.SequenceMatcher(
            None, re.sub(r"\s+", " ", truth.lower()),
            re.sub(r"\s+", " ", out.lower())).ratio()
        print(f"{name:8s} png={len(png):6d}B truth_chars={len(truth):4d} "
              f"ocr_chars={len(out):4d} token_recall={recall:.2f} "
              f"char_sim={sim:.2f} ms={[round(t) for t in times]}")
        print(f"  ocr: {out[:220]!r}")
        if name in ("english", "urdu") and (recall < a.min_recall or not out):
            fail = True
    print("FAIL" if fail else "PASS")
    return 1 if fail else 0


if __name__ == "__main__":
    sys.exit(main())
