from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "assets" / "app-icon.png"
OUTPUT = ROOT / "assets" / "app-icon.ico"
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)


def main() -> None:
    source = Image.open(SOURCE).convert("RGBA")
    edge = min(source.size)
    left = (source.width - edge) // 2
    top = (source.height - edge) // 2
    source = source.crop((left, top, left + edge, top + edge))

    mask = Image.new("L", source.size, 0)
    radius = round(edge * 0.145)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, edge - 1, edge - 1), radius=radius, fill=255
    )
    mask = mask.filter(ImageFilter.GaussianBlur(max(1, edge // 768)))
    source.putalpha(mask)

    # Keep the generated mark crisp when Windows renders it in the taskbar.
    source = source.resize((1024, 1024), Image.Resampling.LANCZOS)
    source = source.filter(ImageFilter.UnsharpMask(radius=1.0, percent=115, threshold=2))
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    source.save(OUTPUT, format="ICO", sizes=[(size, size) for size in SIZES])


if __name__ == "__main__":
    main()

