#!/usr/bin/env python3
"""Build 512x512 Discord icons for SIGNAL's built-in app ids.

Usage (from repo root):  py scripts/build-discord-icons.py

Output: assets/discord-icons/<id>.png + assets/discord-icons/manifest.json

Sources (in order), fetched via jsDelivr:
  1. homarr-labs/dashboard-icons  (PNG)   license: Apache-2.0
  2. selfhst/icons                (PNG)   license: CC-BY-4.0
  3. simple-icons/simple-icons    (SVG)   license: CC0-1.0
     SVG sources are rasterized when a rasterizer is importable
     (resvg-py preferred: `py -m pip install --user resvg-py`;
     cairosvg also supported). Pillow alone cannot parse SVG, so
     without a rasterizer SVG-only ids are reported missing.

Normalization: RGBA, trim fully-transparent borders, scale (aspect preserved,
LANCZOS) to fit a ~400x400 content box (11% padding of 512 per side),
centered on a transparent 512x512 canvas. Lossless PNG (optimize=True).
simple-icons glyphs are monochrome and rasterize near-black, which is
invisible on Discord's dark UI (#1E1F22); they are filled with #EDEDED
(alpha preserved) before normalization.

Licenses above were verified against each repo (GitHub API SPDX id +
LICENSE file) on 2026-12-18. Note: homarr-labs/dashboard-icons is
Apache-2.0, not CC0.
"""

from __future__ import annotations

import hashlib
import io
import json
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

from PIL import Image

try:
    import resvg_py  # preferred SVG rasterizer (self-contained wheels)
except Exception:
    resvg_py = None

try:
    import cairosvg  # fallback SVG rasterizer (needs native cairo)
except Exception:
    cairosvg = None

HAS_RASTERIZER = resvg_py is not None or cairosvg is not None

CANVAS = 512
PAD_FRACTION = 0.11
PAD_PX = round(CANVAS * PAD_FRACTION)  # 56
CONTENT_BOX = CANVAS - 2 * PAD_PX  # 400
TIMEOUT = 30
UA = "SIGNAL-discord-icons/1.0"
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
WARN_BYTES = 80 * 1024

REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "assets" / "discord-icons"

HOMARR = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/{slug}.png"
SELFHST = "https://cdn.jsdelivr.net/gh/selfhst/icons/png/{slug}.png"
SIMPLE = "https://cdn.jsdelivr.net/gh/simple-icons/simple-icons/icons/{slug}.svg"

# (app id, primary slug) -- primary slug is the homarr-labs slug.
APPS: list[tuple[str, str]] = [
    ("t3-code", "t3-code"),
    ("claude-desktop", "claude"),
    ("cursor", "cursor"),
    ("windsurf", "windsurf"),
    ("vscode-insiders", "vscode"),
    ("zed", "zed"),
    ("intellij-idea", "intellij-idea"),
    ("webstorm", "webstorm"),
    ("pycharm", "pycharm"),
    ("rustrover", "rustrover"),
    ("android-studio", "android-studio"),
    ("visual-studio", "visual-studio"),
    ("windows-terminal", "windows-terminal"),
    ("warp", "warp"),
    ("postman", "postman"),
    ("docker-desktop", "docker"),
    ("dbeaver", "dbeaver"),
    ("bruno", "bruno"),
    ("sublime-text", "sublime-text"),
    ("neovim", "neovim"),
    ("photoshop", "adobe-photoshop"),
    ("illustrator", "adobe-illustrator"),
    ("premiere-pro", "adobe-premiere-pro"),
    ("after-effects", "adobe-after-effects"),
    ("davinci-resolve", "davinci-resolve"),
    ("autocad", "autocad"),
    ("sketchup", "sketchup"),
    ("revit", "revit"),
    ("unreal-engine", "unreal-engine"),
    ("unity", "unity"),
    ("aseprite", "aseprite"),
    ("krita", "krita"),
    ("gimp", "gimp"),
    ("obs-studio", "obs-studio"),
    ("fl-studio", "fl-studio"),
    ("ableton-live", "ableton-live"),
    ("audacity", "audacity"),
    ("obsidian", "obsidian"),
    ("notion", "notion"),
    ("microsoft-word", "microsoft-word"),
    ("microsoft-excel", "microsoft-excel"),
    ("microsoft-powerpoint", "microsoft-powerpoint"),
    ("libreoffice", "libreoffice"),
    ("zen-browser", "zen-browser"),
    ("arc", "arc"),
    ("chrome", "google-chrome"),
    ("brave", "brave"),
    ("firefox", "firefox"),
    ("microsoft-edge", "microsoft-edge"),
    ("vivaldi", "vivaldi"),
    ("opera", "opera"),
]

# Same-product alternate slugs, verified present in homarr-labs/dashboard-icons
# (repo tree.json) because the primary slug is absent there.
HOMARR_ALT: dict[str, list[str]] = {
    "claude-desktop": ["claude", "claude-ai"],
    "intellij-idea": ["intellij-idea", "intellij"],
    "sketchup": ["sketchup", "sketchup-make"],
    "ableton-live": ["ableton-live", "ableton"],
}

# selfhst/icons slugs that differ from the homarr primary (verified via the
# repo's index.json Reference fields). Default: primary slug.
SELFHST_SLUG: dict[str, str] = {
    "vscode-insiders": "visual-studio-code",
}

# simple-icons slugs that differ from the homarr primary (verified to return
# HTTP 200 on jsDelivr). Default: primary slug.
SIMPLE_SLUG: dict[str, str] = {
    "vscode-insiders": "visualstudiocode",
    "visual-studio": "visualstudio",
    "windows-terminal": "windowsterminal",
    "sublime-text": "sublimetext",
    "photoshop": "adobephotoshop",
    "illustrator": "adobeillustrator",
    "premiere-pro": "adobepremierepro",
    "after-effects": "adobeaftereffects",
    "davinci-resolve": "davinciresolve",
    "revit": "autodeskrevit",
    "unreal-engine": "unrealengine",
    "obs-studio": "obsstudio",
    "ableton-live": "abletonlive",
    "microsoft-word": "microsoftword",
    "microsoft-excel": "microsoftexcel",
    "microsoft-powerpoint": "microsoftpowerpoint",
    "zen-browser": "zenbrowser",
    "chrome": "googlechrome",
    "firefox": "firefoxbrowser",
    "microsoft-edge": "microsoftedge",
    "intellij-idea": "intellijidea",
    "android-studio": "androidstudio",
}


def fetch(url: str) -> tuple[int | None, bytes | None]:
    """GET url with one retry on transient failures. Returns (status, body)."""
    last_status: int | None = None
    for attempt in range(2):
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        try:
            with urllib.request.urlopen(req, timeout=TIMEOUT) as resp:
                return resp.status, resp.read()
        except urllib.error.HTTPError as e:
            last_status = e.code
            body = None
            try:
                body = e.read()
            except Exception:
                pass
            if e.code == 404:
                return 404, body
            if attempt == 0 and e.code in (403, 429) or (e.code and 500 <= e.code < 600):
                time.sleep(1.5)
                continue
            return last_status, body
        except Exception:
            if attempt == 0:
                time.sleep(1.5)
                continue
            return None, None
    return last_status, None


def normalize(data: bytes) -> bytes | None:
    """Normalize PNG bytes to a 512x512 RGBA PNG. None if unusable/blank."""
    try:
        with Image.open(io.BytesIO(data)) as im:
            im.load()
            img = im.convert("RGBA")
    except Exception:
        return None

    # Trim fully-transparent borders.
    bbox = img.getchannel("A").getbbox()
    if bbox is None:
        return None  # fully transparent -> blank icon, do not use
    if bbox != (0, 0, img.width, img.height):
        img = img.crop(bbox)

    scale = min(CONTENT_BOX / img.width, CONTENT_BOX / img.height)
    new_w = max(1, round(img.width * scale))
    new_h = max(1, round(img.height * scale))
    resample = getattr(Image, "Resampling", Image).LANCZOS
    img = img.resize((new_w, new_h), resample)

    canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    canvas.alpha_composite(img, ((CANVAS - new_w) // 2, (CANVAS - new_h) // 2))

    buf = io.BytesIO()
    canvas.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def rasterize_svg(data: bytes) -> bytes | None:
    """Rasterize SVG bytes at 1024px (downscaled later by normalize()).

    Prefers resvg-py (bundled native resvg); falls back to cairosvg.
    Returns None when no rasterizer is available or rasterization fails.
    """
    if resvg_py is not None:
        try:
            return resvg_py.svg_to_bytes(
                svg_string=data.decode("utf-8", errors="replace"),
                width=1024,
                height=1024,
            )
        except Exception:
            pass
    if cairosvg is not None:
        try:
            return cairosvg.svg2png(
                bytestring=data, output_width=1024, output_height=1024
            )
        except Exception:
            pass
    return None


def fill_solid(data: bytes, rgb: tuple[int, int, int]) -> bytes | None:
    """Recolor every pixel to `rgb`, preserving the alpha channel.

    Used for monochrome simple-icons glyphs: their rasterized fill is
    black, which vanishes on Discord's dark background.
    """
    try:
        with Image.open(io.BytesIO(data)) as im:
            im.load()
            rgba = im.convert("RGBA")
    except Exception:
        return None
    solid = Image.new("RGBA", rgba.size, (*rgb, 255))
    solid.putalpha(rgba.getchannel("A"))
    buf = io.BytesIO()
    solid.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def looks_like_svg(data: bytes | None) -> bool:
    if not data:
        return False
    head = data[:512].lstrip().lower()
    return head.startswith(b"<?xml") or head.startswith(b"<svg")


def build_one(app_id: str, primary: str) -> tuple[dict | None, dict]:
    """Try each source in order. Returns (icon_entry|None, missing_entry)."""
    tried: list[str] = []
    svg_found = False
    svg_raster_failed = False

    sources: list[tuple[str, str, str]] = []
    for slug in HOMARR_ALT.get(app_id, [primary]):
        sources.append(("homarr-labs/dashboard-icons", "Apache-2.0",
                        HOMARR.format(slug=slug)))
    sources.append(("selfhst/icons", "CC-BY-4.0",
                    SELFHST.format(slug=SELFHST_SLUG.get(app_id, primary))))
    sources.append(("simple-icons/simple-icons", "CC0-1.0",
                    SIMPLE.format(slug=SIMPLE_SLUG.get(app_id, primary))))

    for repo, license_, url in sources:
        is_svg = url.endswith(".svg")
        tried.append(url)
        status, body = fetch(url)
        if status != 200 or not body:
            continue

        if is_svg:
            if not looks_like_svg(body):
                continue
            svg_found = True
            png = rasterize_svg(body)
            if png is None:
                svg_raster_failed = HAS_RASTERIZER
                continue
            if repo == "simple-icons/simple-icons":
                filled = fill_solid(png, (237, 237, 237))  # #EDEDED
                if filled is None:
                    continue
                png = filled
            data = png
        else:
            if not body.startswith(PNG_MAGIC):
                continue
            data = body

        out = normalize(data)
        if out is None:
            continue  # blank/corrupt source; try next source

        out_path = OUT_DIR / f"{app_id}.png"
        out_path.write_bytes(out)
        if len(out) > WARN_BYTES:
            print(f"  WARN {app_id}: {len(out)} bytes (>80KB), written anyway")
        return {
            "id": app_id,
            "file": f"{app_id}.png",
            "width": CANVAS,
            "height": CANVAS,
            "sha256": hashlib.sha256(out).hexdigest(),
            "bytes": len(out),
            "sourceRepo": repo,
            "sourceUrl": url,
            "license": license_,
            # Indication of changes (required for CC-BY-4.0 selfhst/icons;
            # recorded for every icon since all are resized/padded).
            "modified": "resized and padded to 512x512 PNG",
        }, {"id": app_id, "reason": "", "tried": tried}

    if svg_found and not HAS_RASTERIZER:
        reason = (
            "No PNG in homarr-labs/dashboard-icons or selfhst/icons; "
            "simple-icons/simple-icons provides SVG only and no SVG "
            "rasterizer (resvg-py/cairosvg) is available"
        )
    elif svg_found:
        reason = (
            "No usable PNG in homarr-labs/dashboard-icons or selfhst/icons; "
            "simple-icons/simple-icons SVG rasterization failed"
        )
    else:
        reason = (
            "Not found in homarr-labs/dashboard-icons, selfhst/icons, "
            "or simple-icons/simple-icons"
        )
    _ = svg_raster_failed
    return None, {"id": app_id, "reason": reason, "tried": tried}


def main() -> int:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    icons: list[dict] = []
    missing: list[dict] = []

    for app_id, primary in APPS:
        print(f"[{app_id}] ...", flush=True)
        entry, miss = build_one(app_id, primary)
        if entry is not None:
            icons.append(entry)
            print(f"[{app_id}] OK {entry['bytes']} bytes <- {entry['sourceRepo']}")
        else:
            missing.append(miss)
            # Remove any stale file so the folder matches the manifest.
            stale = OUT_DIR / f"{app_id}.png"
            if stale.exists():
                stale.unlink()
            print(f"[{app_id}] MISSING ({miss['reason']})")

    icons.sort(key=lambda e: e["id"])
    missing.sort(key=lambda e: e["id"])
    generated = (
        datetime.now(timezone.utc).isoformat().replace("+00:00", "Z")
    )
    manifest = {
        "generatedAt": generated,
        "canvas": [CANVAS, CANVAS],
        "icons": icons,
        "missing": missing,
    }
    manifest_path = OUT_DIR / "manifest.json"
    manifest_path.write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )

    png_bytes = sum(e["bytes"] for e in icons)
    folder_bytes = sum(p.stat().st_size for p in OUT_DIR.iterdir() if p.is_file())
    print()
    print(f"Built: {len(icons)}  Missing: {len(missing)}  Total: {len(APPS)}")
    print(f"PNG bytes: {png_bytes} ({png_bytes / 1024:.1f} KB); "
          f"folder total: {folder_bytes / 1024:.1f} KB")
    big = [e for e in icons if e["bytes"] > WARN_BYTES]
    if big:
        print("Outliers >80KB: " + ", ".join(
            f"{e['id']}={e['bytes']}" for e in big))
    print(f"Manifest: {manifest_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
