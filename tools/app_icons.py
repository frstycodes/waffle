"""Writes Waffle's app icons from the Icon Composer files in design/icon, drawn by Icon Composer's own renderer.

    python3 tools/app_icons.py [name ...]

Writes assets/brand/icons/*.png (one per `AppIcon` in src/app_icon.rs; only the named ones when names are given), the website's copies in site/public/icons, and
from the default (ball) what release builds embed: assets/macos/Assets.car (the layered icon macOS 26 and later
lights, darkens and tints), assets/macos/AppIcon.icns (macOS 14 and 15, and the disk image) and assets/windows/app.ico.
Needs macOS with Xcode 26 or later, and Pillow.
"""

import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "design/icon"
OUT = ROOT / "assets/brand/icons"
SITE = ROOT / "site/public/icons"
# Names match `AppIcon` in src/app_icon.rs: the coats, the first the default, then the one-offs design/icon/special.mjs draws.
ICONS = ["ball", "puddle", "tongue", "potato", "bath", "coat", "belly", "grass"]
ICONS += ["blueprint", "pixel", "groovy", "neon", "balloon"]
SIZE = 512
SITE_SIZE = 256
# Apple's icon grid: the tile is 824 of 1024, the rest clear, so an icon set by an app matches its Dock neighbours.
GRID = 824 / 1024
RENDITIONS = {"light": "Default", "dark": "Dark"}


def main():
    ictool = developer_dir() / "../Applications/Icon Composer.app/Contents/Executables/ictool"
    if not ictool.exists():
        raise SystemExit("Icon Composer not found; it comes with Xcode 26 and later")
    icons = sys.argv[1:] or ICONS
    if unknown := set(icons) - set(ICONS):
        raise SystemExit(f"no such icon: {', '.join(sorted(unknown))}")
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        jobs = [(icon, look) for icon in icons for look in RENDITIONS]
        with ThreadPoolExecutor(4) as pool:
            tiles = dict(zip(jobs, pool.map(lambda job: render(ictool, *job, tmp), jobs)))
        for icon in icons:
            save(on_grid(tiles[icon, "light"], SIZE), OUT / f"{icon}.png")
            if SITE.parent.exists():
                SITE.mkdir(exist_ok=True)
                for look in RENDITIONS:
                    save(tiles[icon, look].resize((SITE_SIZE, SITE_SIZE), Image.LANCZOS), SITE / f"{icon}-{look}.png")
        if ICONS[0] not in icons:
            return
        default = tiles[ICONS[0], "light"]
        # Windows draws icons edge to edge.
        default.save(ROOT / "assets/windows/app.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
        write_icns(on_grid(default, 1024), tmp, ROOT / "assets/macos/AppIcon.icns")
        write_car(tmp, ROOT / "assets/macos/Assets.car")


def developer_dir():
    return Path(subprocess.run(["xcode-select", "-p"], check=True, capture_output=True, text=True).stdout.strip())


def render(ictool, icon, look, tmp):
    path = tmp / f"{icon}-{look}.png"
    subprocess.run(
        [ictool, SOURCE / f"{icon}.icon", "--export-image", "--output-file", path, "--platform", "macOS", "--rendition", RENDITIONS[look], "--width", "1024", "--height", "1024", "--scale", "1"],
        check=True,
        capture_output=True,
    )
    return Image.open(path).convert("RGBA")


def on_grid(tile, size):
    side = round(size * GRID)
    canvas = Image.new("RGBA", (size, size))
    canvas.paste(tile.resize((side, side), Image.LANCZOS), ((size - side) // 2,) * 2)
    return canvas


def save(image, path):
    image.save(path, optimize=True)
    print("wrote", path.relative_to(ROOT))


def write_icns(image, tmp, path):
    iconset = tmp / "AppIcon.iconset"
    iconset.mkdir()
    for n in (16, 32, 128, 256, 512):
        image.resize((n, n), Image.LANCZOS).save(iconset / f"icon_{n}x{n}.png")
        image.resize((n * 2, n * 2), Image.LANCZOS).save(iconset / f"icon_{n}x{n}@2x.png")
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", path], check=True)
    print("wrote", path.relative_to(ROOT))


def write_car(tmp, path):
    source = tmp / "AppIcon.icon"
    shutil.copytree(SOURCE / f"{ICONS[0]}.icon", source)
    out = tmp / "car"
    out.mkdir()
    subprocess.run(
        ["xcrun", "actool", source, "--compile", out, "--platform", "macosx", "--minimum-deployment-target", "14.0", "--app-icon", "AppIcon", "--output-partial-info-plist", tmp / "icon.plist"],
        check=True,
        capture_output=True,
    )
    shutil.copy(out / "Assets.car", path)
    print("wrote", path.relative_to(ROOT))


if __name__ == "__main__":
    main()
