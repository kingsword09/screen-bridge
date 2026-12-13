#!/usr/bin/env python3
"""Generate platform icon assets from the ScreenBridge artwork.

The script keeps the source artwork in assets/ and writes derived files below
dist/icons/. It needs Pillow. macOS also needs iconutil to build the .icns file.
"""

from __future__ import annotations

import argparse
import io
import pathlib
import struct
import subprocess

from PIL import Image


ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_SOURCE = ROOT / "assets/screenbridge-icon.png"
DEFAULT_FOREGROUND = ROOT / "assets/screenbridge-icon-foreground.png"
MAC_ICONSET_SIZES = (16, 32, 128, 256, 512)
ANDROID_DENSITIES = (
    ("mdpi", 48, 108),
    ("hdpi", 72, 162),
    ("xhdpi", 96, 216),
    ("xxhdpi", 144, 324),
    ("xxxhdpi", 192, 432),
)
LINUX_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)


def save_png(image: Image.Image, path: pathlib.Path, size: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    image.resize((size, size), Image.Resampling.LANCZOS).save(path, "PNG", optimize=True)


def save_adaptive_foreground(image: Image.Image, path: pathlib.Path, size: int) -> None:
    """Place the artwork inside Android's 66dp safe zone on a 108dp canvas."""
    safe_size = round(size * 66 / 108)
    artwork = image.copy()
    artwork.thumbnail((safe_size, safe_size), Image.Resampling.LANCZOS)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    offset = ((size - artwork.width) // 2, (size - artwork.height) // 2)
    canvas.alpha_composite(artwork, offset)
    path.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(path, "PNG", optimize=True)


def bmp_bytes(image: Image.Image) -> bytes:
    image = image.convert("RGBA")
    width, height = image.size
    raw = image.tobytes("raw", "BGRA")
    rows = [raw[row * width * 4 : (row + 1) * width * 4] for row in range(height)]
    pixels = b"".join(reversed(rows))
    mask_row = b"\0" * (((width + 31) // 32) * 4)
    header = struct.pack(
        "<IiiHHIIiiII",
        40,
        width,
        height * 2,
        1,
        32,
        0,
        width * height * 4,
        0,
        0,
        0,
        0,
    )
    return header + pixels + mask_row * height


def png_bytes(image: Image.Image) -> bytes:
    output = io.BytesIO()
    image.save(output, "PNG", optimize=True)
    return output.getvalue()


def write_ico(source: Image.Image, path: pathlib.Path) -> None:
    entries: list[tuple[int, bytes]] = []
    for size in (16, 24, 32, 48, 64, 256):
        image = source.resize((size, size), Image.Resampling.LANCZOS)
        entries.append((size, png_bytes(image) if size == 256 else bmp_bytes(image)))

    header = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    offset = 6 + 16 * len(entries)
    for size, data in entries:
        width = size if size < 256 else 0
        height = size if size < 256 else 0
        header.extend(struct.pack("<BBBBHHII", width, height, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    for _, data in entries:
        header.extend(data)

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(header)


def write_android(source: Image.Image, foreground: Image.Image, out: pathlib.Path) -> None:
    android = out / "android"
    for density, legacy_size, adaptive_size in ANDROID_DENSITIES:
        save_png(source, android / f"mipmap-{density}/ic_launcher.png", legacy_size)
        save_adaptive_foreground(
            foreground,
            android / f"drawable-{density}/ic_launcher_fg.png",
            adaptive_size,
        )

    (android / "drawable/ic_launcher_bg.xml").parent.mkdir(parents=True, exist_ok=True)
    (android / "drawable/ic_launcher_bg.xml").write_text(
        """<?xml version=\"1.0\" encoding=\"utf-8\"?>
<vector xmlns:android=\"http://schemas.android.com/apk/res/android\"
    android:width=\"108dp\"
    android:height=\"108dp\"
    android:viewportWidth=\"108\"
    android:viewportHeight=\"108\">
    <path android:fillColor=\"#0A1020\" android:pathData=\"M0,0h108v108h-108z\" />
</vector>
""",
        encoding="utf-8",
    )
    (android / "mipmap-anydpi-v26/ic_launcher.xml").parent.mkdir(parents=True, exist_ok=True)
    (android / "mipmap-anydpi-v26/ic_launcher.xml").write_text(
        """<?xml version=\"1.0\" encoding=\"utf-8\"?>
<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">
    <background android:drawable=\"@drawable/ic_launcher_bg\" />
    <foreground android:drawable=\"@drawable/ic_launcher_fg\" />
</adaptive-icon>
""",
        encoding="utf-8",
    )


def write_macos(source: Image.Image, out: pathlib.Path) -> None:
    iconset = out / "macos/AppIcon.iconset"
    for base_size in MAC_ICONSET_SIZES:
        for scale in (1, 2):
            size = base_size * scale
            suffix = "" if scale == 1 else "@2x"
            save_png(source, iconset / f"icon_{base_size}x{base_size}{suffix}.png", size)

    iconutil = pathlib.Path("/usr/bin/iconutil")
    if not iconutil.exists():
        print("warning: iconutil not found, kept the macOS .iconset directory")
        return
    subprocess.run(
        [str(iconutil), "-c", "icns", "-o", str(out / "macos/ScreenBridge.icns"), str(iconset)],
        check=True,
    )


def write_linux(source: Image.Image, out: pathlib.Path) -> None:
    for size in LINUX_SIZES:
        save_png(source, out / f"linux/hicolor/{size}x{size}/apps/screenbridge.png", size)


def write_apple(source: Image.Image, out: pathlib.Path) -> None:
    save_png(source, out / "apple/ScreenBridge-1024.png", 1024)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=pathlib.Path, default=DEFAULT_SOURCE)
    parser.add_argument("--foreground", type=pathlib.Path, default=DEFAULT_FOREGROUND)
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / "dist/icons")
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    source_path = args.source.resolve()
    foreground_path = args.foreground.resolve()
    out = args.out.resolve()
    if not source_path.is_file():
        raise SystemExit(f"source icon not found: {source_path}")
    if not foreground_path.is_file():
        raise SystemExit(f"foreground icon not found: {foreground_path}")

    source = Image.open(source_path).convert("RGBA")
    foreground = Image.open(foreground_path).convert("RGBA")
    write_apple(source, out)
    write_macos(source, out)
    write_ico(source, out / "windows/ScreenBridge.ico")
    write_android(source, foreground, out)
    write_linux(source, out)
    print(f"generated platform icons in {out}")


if __name__ == "__main__":
    main()
