"""Generate SIGNAL's owner-approved Relay brand assets from exact geometry.

The master is ``design/brand/relay-symbol.svg``: three polygons on a 600x600
transparent canvas. Every PNG and ICO frame is rendered from the polygon
coordinates below, not upscaled from the supplied raster reference.

Geometry measured from the approved 600x600 reference:

    top green     (144,180) (376,180) (456,260) (224,260)
    white relay   (224,260) (296,260) (376,340) (304,340)
    bottom green  (144,340) (376,340) (456,420) (224,420)

Colours are exactly #B1DF84 and #EDEDED. The canvas is genuinely transparent.

Run: python design/generate_icons.py
"""

from __future__ import annotations

from io import BytesIO
from pathlib import Path
import struct

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "src-tauri" / "icons"
BRAND_DIR = ROOT / "public" / "assets" / "brand"
ARTWORK_DIR = ROOT / "public" / "assets" / "artwork"
DESIGN_BRAND_DIR = ROOT / "design" / "brand"
DISCORD_ASSETS_DIR = ROOT / "design" / "discord-assets"
DISCORD_UPLOAD_DIR = DISCORD_ASSETS_DIR / "upload-package-transparent"
EVIDENCE_DIR = ROOT / "docs" / "verification" / "sig-relay-brand"

VIEWBOX = 600
MARK_LEFT = 144
MARK_TOP = 180
MARK_WIDTH = 312
MARK_HEIGHT = 240
GREEN = "#B1DF84"
LIGHT = "#EDEDED"

# Points are clockwise in the 600x600 reference coordinate system.
POLYGONS: tuple[tuple[tuple[tuple[int, int], ...], str], ...] = (
    (((144, 180), (376, 180), (456, 260), (224, 260)), GREEN),
    (((224, 260), (296, 260), (376, 340), (304, 340)), LIGHT),
    (((144, 340), (376, 340), (456, 420), (224, 420)), GREEN),
)

SIZES = (16, 24, 32, 48, 64, 128, 256, 512, 1024)
ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)

# Optical sizing: small taskbar/tray frames get proportionally more of the
# mark so the three bands stay legible. The mark is wide (312:240), so the
# vertical padding is naturally larger than the horizontal padding.
FRACTIONS = {
    16: 1.00,
    24: 0.96,
    32: 0.96,
    48: 0.94,
    64: 0.92,
    128: 0.90,
    256: 0.88,
    512: 0.86,
    1024: 0.84,
}

DISCORD_SIZE = 1024
DISCORD_FRACTION = 800 / DISCORD_SIZE

def rgba(hex_colour: str) -> tuple[int, int, int, int]:
    value = hex_colour.lstrip("#")
    return (
        int(value[0:2], 16),
        int(value[2:4], 16),
        int(value[4:6], 16),
        255,
    )


def render_svg() -> str:
    rows = "\n".join(
        f'  <polygon fill="{colour}" points="{" ".join(f"{x},{y}" for x, y in points)}"/>'
        for points, colour in POLYGONS
    )
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 600" '
        'width="600" height="600" role="img" aria-labelledby="title desc">\n'
        '  <title id="title">SIGNAL Relay symbol</title>\n'
        '  <desc id="desc">Three-polygon geometric relay mark in green #B1DF84 '
        'and white #EDEDED on a transparent background.</desc>\n'
        f"{rows}\n"
        "</svg>\n"
    )


def render_layers(size: int, supersample: int, mapped: list[list[tuple[float, float]]]) -> Image.Image:
    """Composite solid colour layers with an independent union alpha mask.

    Using the green fill as the base keeps every outer green edge clean. The
    light relay band is composited with its own antialiased mask, so it never
    picks up a dark or light canvas fringe. The union mask supplies the final
    alpha and keeps shared polygon edges fully opaque.
    """
    canvas_size = size * supersample
    masks: list[Image.Image] = []
    union_hi = Image.new("L", (canvas_size, canvas_size), 0)
    union_draw = ImageDraw.Draw(union_hi)

    for points in mapped:
        mask = Image.new("L", (canvas_size, canvas_size), 0)
        ImageDraw.Draw(mask).polygon(points, fill=255)
        masks.append(mask.resize((size, size), Image.Resampling.LANCZOS))
        union_draw.polygon(points, fill=255)

    canvas = Image.new("RGB", (size, size), rgba(GREEN)[:3])
    for (_, colour), mask in zip(POLYGONS, masks):
        if colour != GREEN:
            canvas = Image.composite(
                Image.new("RGB", (size, size), rgba(colour)[:3]), canvas, mask
            )

    image = canvas.convert("RGBA")
    image.putalpha(union_hi.resize((size, size), Image.Resampling.LANCZOS))

    # Keep fully transparent pixels genuinely empty while preserving the
    # antialiased colour of partial edge pixels.
    empty = image.getchannel("A").point(lambda a: 255 if a == 0 else 0)
    return Image.composite(Image.new("RGBA", (size, size), (0, 0, 0, 0)), image, empty)


def render_mark(size: int, fraction: float) -> Image.Image:
    """Render the mark into a transparent square at the requested optical size."""
    supersample = 8 if size <= 64 else 4
    box = size * fraction
    scale = box / MARK_WIDTH
    offset_x = (size - MARK_WIDTH * scale) / 2
    offset_y = (size - MARK_HEIGHT * scale) / 2

    mapped = [
        [
            (
                ((x - MARK_LEFT) * scale + offset_x) * supersample,
                ((y - MARK_TOP) * scale + offset_y) * supersample,
            )
            for x, y in points
        ]
        for points, _ in POLYGONS
    ]
    return render_layers(size, supersample, mapped)


def render_reference(size: int = VIEWBOX) -> Image.Image:
    """Render the approved 600x600 layout without optical re-padding."""
    supersample = 4
    scale = size / VIEWBOX
    mapped = [
        [((x * scale) * supersample, (y * scale) * supersample) for x, y in points]
        for points, _ in POLYGONS
    ]
    return render_layers(size, supersample, mapped)


def write_ico(path: Path, frames: dict[int, Image.Image]) -> None:
    """Write PNG-compressed ICO frames from each optically sized source frame."""
    payloads = []
    for size in ICO_SIZES:
        buffer = BytesIO()
        frames[size].save(buffer, format="PNG", optimize=True)
        payloads.append((size, buffer.getvalue()))

    offset = 6 + 16 * len(payloads)
    header = bytearray(struct.pack("<HHH", 0, 1, len(payloads)))
    directory = bytearray()
    body = bytearray()
    for size, data in payloads:
        byte_size = size % 256  # 256 is encoded as 0 in an ICO directory.
        directory += struct.pack(
            "<BBBBHHII", byte_size, byte_size, 0, 0, 1, 32, len(data), offset
        )
        body += data
        offset += len(data)
    path.write_bytes(header + directory + body)


def contact_sheet(frames: dict[int, Image.Image]) -> Image.Image:
    """Small-size readability evidence on dark and light desktop surfaces."""
    width = 1200
    height = 840
    sheet = Image.new("RGB", (width, height), (13, 15, 12))
    draw = ImageDraw.Draw(sheet)
    font = ImageFont.load_default()
    title_font = ImageFont.load_default(size=22)
    label_font = ImageFont.load_default(size=11)
    muted = (142, 148, 134)
    accent = (177, 223, 132)

    draw.text((40, 26), "SIGNAL Relay symbol — small-size readability", font=title_font, fill=(238, 239, 232))
    draw.text((40, 54), "Exact geometry rendered at each optical size; actual pixels and nearest-neighbour zooms.", font=font, fill=muted)

    panels = (
        ("Dark surface  #101010", 40, 92, (16, 16, 16), (238, 239, 232)),
        ("Light surface  #F4F2EE", 40, 450, (244, 242, 238), (26, 24, 20)),
    )
    sizes = (16, 24, 32, 48, 64, 128, 256)
    for label, x, y, background, text_colour in panels:
        draw.rounded_rectangle((x, y, width - 40, y + 320), radius=10, fill=background)
        draw.text((x + 20, y + 16), label, font=font, fill=text_colour)
        cursor = x + 24
        for size in sizes:
            icon = frames[size]
            top = y + 78
            sheet.paste(icon, (cursor, top), icon)
            draw.text((cursor, top + size + 8), f"{size}px", font=label_font, fill=text_colour)
            cursor += size + 26
        # Nearest-neighbour zoom strip for the three most constrained sizes.
        zoom_y = y + 218
        draw.text((x + 20, zoom_y - 18), "Nearest-neighbour zoom", font=label_font, fill=muted)
        cursor = x + 24
        for size, zoom in ((16, 6), (24, 4), (32, 3), (48, 2)):
            icon = frames[size].resize((size * zoom, size * zoom), Image.Resampling.NEAREST)
            sheet.paste(icon, (cursor, zoom_y), icon)
            draw.text((cursor, zoom_y + size * zoom + 4), f"{size}px ×{zoom}", font=label_font, fill=text_colour)
            cursor += size * zoom + 24

    draw.text((40, height - 30), "Master: design/brand/relay-symbol.svg  ·  green #B1DF84  ·  white #EDEDED  ·  transparent canvas", font=label_font, fill=accent)
    return sheet


def main() -> None:
    for directory in (
        ICON_DIR,
        BRAND_DIR,
        ARTWORK_DIR,
        DESIGN_BRAND_DIR,
        DISCORD_ASSETS_DIR,
        DISCORD_UPLOAD_DIR,
        EVIDENCE_DIR,
    ):
        directory.mkdir(parents=True, exist_ok=True)

    svg = render_svg()
    (DESIGN_BRAND_DIR / "relay-symbol.svg").write_text(svg, encoding="utf-8")

    frames = {size: render_mark(size, FRACTIONS[size]) for size in SIZES}

    for size, image in frames.items():
        image.save(ICON_DIR / f"{size}x{size}.png", format="PNG", optimize=True)

    frames[1024].save(ICON_DIR / "icon.png", format="PNG", optimize=True)
    frames[256].save(ICON_DIR / "128x128@2x.png", format="PNG", optimize=True)
    frames[32].save(ICON_DIR / "tray.png", format="PNG", optimize=True)
    write_ico(ICON_DIR / "icon.ico", frames)
    write_ico(DESIGN_BRAND_DIR / "relay-symbol.ico", frames)

    frames[1024].save(DESIGN_BRAND_DIR / "relay-symbol-1024.png", format="PNG", optimize=True)
    frames[32].save(ROOT / "public" / "favicon.png", format="PNG", optimize=True)
    frames[256].save(BRAND_DIR / "signal_neutral.png", format="PNG", optimize=True)

    discord = render_mark(DISCORD_SIZE, DISCORD_FRACTION)
    discord.save(ARTWORK_DIR / "signal_neutral.png", format="PNG", optimize=True)
    discord.save(DISCORD_ASSETS_DIR / "signal_neutral.png", format="PNG", optimize=True)
    discord.save(DISCORD_UPLOAD_DIR / "signal_neutral.png", format="PNG", optimize=True)

    render_reference(VIEWBOX).save(EVIDENCE_DIR / "reference-600.png", format="PNG", optimize=True)
    contact_sheet(frames).save(EVIDENCE_DIR / "readability.png", format="PNG", optimize=True)


if __name__ == "__main__":
    main()
