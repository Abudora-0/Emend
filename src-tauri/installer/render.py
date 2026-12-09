"""Render the NSIS sidebar and header bitmaps from art.html.

Needs Microsoft Edge and Pillow. Run: python src-tauri/installer/render.py
"""
import base64
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
FONTS = HERE.parent.parent / "src" / "assets" / "fonts"
EDGE = Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")

FACES = [
    ("Unbounded", "600", "unbounded-latin.woff2"),
    ("Onest", "400 700", "onest-latin.woff2"),
    ("Azeret Mono", "400 500", "azeret-mono-latin.woff2"),
]

# Element, CSS size, output file. The page renders at 2x and is scaled down.
TARGETS = [("sidebar", (164, 314), "sidebar.bmp"), ("header", (150, 57), "header.bmp")]


def font_css():
    rules = []
    for family, weight, file in FACES:
        data = base64.b64encode((FONTS / file).read_bytes()).decode()
        rules.append(
            f'@font-face {{ font-family: "{family}"; font-weight: {weight}; '
            f'src: url(data:font/woff2;base64,{data}) format("woff2"); }}'
        )
    return "\n".join(rules)


def main():
    page = (HERE / "art.html").read_text(encoding="utf-8").replace("/* FONTS */", font_css())
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        html = tmp / "art.html"
        html.write_text(page, encoding="utf-8")
        shot = tmp / "shot.png"
        subprocess.run(
            [
                str(EDGE), "--headless=new", "--disable-gpu", "--hide-scrollbars",
                f"--user-data-dir={tmp / 'profile'}", "--force-device-scale-factor=1",
                "--window-size=328,800", "--virtual-time-budget=2000",
                f"--screenshot={shot}", html.as_uri(),
            ],
            check=True,
            capture_output=True,
        )
        full = Image.open(shot).convert("RGB")

    top = 0
    for name, (w, h), out in TARGETS:
        crop = full.crop((0, top, w * 2, top + h * 2))
        crop.resize((w, h), Image.LANCZOS).save(HERE / out)
        print(f"{out}: {w}x{h}")
        top += h * 2


if __name__ == "__main__":
    sys.exit(main())
