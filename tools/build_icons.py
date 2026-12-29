#!/usr/bin/env python3
# Downscales PNG icon sources in assets/ and builds multi-resolution Windows ICO files.

from pathlib import Path
from PIL import Image

PNG_SIZE = 256
ICO_SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
ICONS = ("exir", "exir-hollow")


def build_icon(assets_dir: Path, stem: str) -> None:
    png_path = assets_dir / f"{stem}.png"
    ico_path = assets_dir / f"{stem}.ico"
    if not png_path.exists():
        raise FileNotFoundError(f"missing icon source: {png_path}")

    with Image.open(png_path) as raw:
        img = raw.convert("RGBA")
        if img.width > PNG_SIZE or img.height > PNG_SIZE:
            resampling = getattr(Image, "Resampling", Image)
            img = img.resize((PNG_SIZE, PNG_SIZE), resampling.LANCZOS)
            img.save(png_path, format="PNG", optimize=True)
        img.save(ico_path, format="ICO", sizes=ICO_SIZES)

    print(
        f"{stem}: png={png_path.stat().st_size}B ico={ico_path.stat().st_size}B"
    )


def main() -> None:
    assets_dir = Path(__file__).resolve().parent.parent / "assets"
    for zone in assets_dir.glob("*:Zone.Identifier"):
        zone.unlink()
    for stem in ICONS:
        build_icon(assets_dir, stem)


if __name__ == "__main__":
    main()
