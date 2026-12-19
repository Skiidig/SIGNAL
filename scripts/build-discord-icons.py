#!/usr/bin/env python3
"""Build 512x512 Discord icons for SIGNAL's built-in app ids.

Usage (from repo root):
  py scripts/build-discord-icons.py                # Tier-2 remote + Tier-1 local
  py scripts/build-discord-icons.py --tier1-only   # refresh Tier-1 mirrors only
  py scripts/build-discord-icons.py --only claude-desktop
                                                   # refresh one Tier-2 icon (+ its
                                                   # Tier-1 mirror / bundled agents
                                                   # icon where applicable)

Output: assets/discord-icons/<id>.png + assets/discord-icons/manifest.json

Tier-2 sources (in order), fetched via jsDelivr:
  1. homarr-labs/dashboard-icons  (PNG)   license: Apache-2.0
  2. selfhst/icons                (PNG)   license: CC-BY-4.0
  3. simple-icons/simple-icons    (SVG)   license: CC0-1.0
     SVG sources are rasterized when a rasterizer is importable
     (resvg-py preferred: `py -m pip install --user resvg-py`;
     cairosvg also supported). Pillow alone cannot parse SVG, so
     without a rasterizer SVG-only ids are reported missing.

Tier-1 mirrors (local repository assets only, no remote fetch):
  The 13 `app_*` Portal keys and `signal_neutral` are copied/normalized from
  existing tracked files in `public/assets/agents/` and
  `public/assets/artwork/` so custom Discord Application IDs can fall back to
  the same jsDelivr CDN URLs as Tier-2 icons. No new artwork is invented.

Normalization: RGBA, trim fully-transparent borders, scale (aspect preserved,
LANCZOS) to fit a ~400x400 content box (11% padding of 512 per side),
centered on a transparent 512x512 canvas. Lossless PNG (optimize=True).
simple-icons glyphs are monochrome and rasterize near-black, which is
invisible on Discord's dark UI (#1E1F22); they are filled with #EDEDED
(alpha preserved) before normalization. The same uniform-black silhouette
recolor applies to any source (e.g. homarr monochrome logos): brand hex
when its contrast against #1E1F22 is >= 2.5, else #EDEDED. A build-time
contrast assertion fails the run for any remaining uniform-black icon or
non-tile icon with mean contrast < 1.05 against #1E1F22.

Each Tier-2 icon also emits a downscaled 128x128 copy to
public/assets/icons/<id>.png for offline-safe Applications-list rendering.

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
LIST_DIR = REPO_ROOT / "public" / "assets" / "icons"
LIST_SIZE = 128
DARK_BG = (0x1E, 0x1F, 0x22)
CONTRAST_FAILURES: list[str] = []

# Brand fills for uniform-black silhouettes whose brand color is bright
# enough on Discord's dark background (contrast >= 2.5); all other
# silhouettes fall back to #EDEDED.
BRAND_FILL: dict[str, tuple[int, int, int]] = {
    "docker-desktop": (0x24, 0x96, 0xED),  # Docker blue (simple-icons)
    "libreoffice": (0x18, 0xA3, 0x03),  # LibreOffice green (simple-icons)
    # Claude brand terracotta (simple-icons `claude` hex). Only used if the
    # monochrome simple-icons SVG fallback ever has to stand in for selfhst.
    "claude-desktop": (0xD9, 0x77, 0x57),
}

# claude-desktop must be the official Claude starburst (terracotta #D97757 on
# transparent), NOT homarr's Anthropic "A\\" tile. selfhst/icons `claude` is
# that starburst; homarr is skipped entirely so it can never win again.
SKIP_SOURCE_REPOS: dict[str, set[str]] = {
    "claude-desktop": {"homarr-labs/dashboard-icons"},
}
PREFERRED_SOURCE_REPO: dict[str, str] = {
    "claude-desktop": "selfhst/icons",
}

AGENTS_DIR = REPO_ROOT / "public" / "assets" / "agents"
CLAUDE_AGENTS_ICON = AGENTS_DIR / "claude-code.png"
CLAUDE_AGENTS_SIZE = 256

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


# Tier-1 Portal keys (and signal_neutral) mirrored from existing tracked
# repository assets so custom Discord Application IDs get CDN fallbacks.
# (icon id / asset key, source relative to REPO_ROOT, license, provenance)
TIER1_LOCAL: list[tuple[str, str, str, str]] = [
    ("app_opencode", "public/assets/agents/opencode.png", "personal-use-only",
     "Copied from public/assets/agents/opencode.png"),
    ("app_codex", "public/assets/agents/codex-desktop.png", "personal-use-only",
     "Copied from public/assets/agents/codex-desktop.png (shared by codex-desktop and codex-cli)"),
    ("app_antigravity", "public/assets/agents/antigravity.png", "personal-use-only",
     "Copied from public/assets/agents/antigravity.png"),
    ("app_command_code", "public/assets/agents/commandcode.png", "personal-use-only",
     "Copied from public/assets/agents/commandcode.png"),
    ("app_hermes", "public/assets/agents/hermes.png", "personal-use-only",
     "Copied from public/assets/agents/hermes.png"),
    ("app_deepseek", "public/assets/agents/deepseek-harness.png", "personal-use-only",
     "Copied from public/assets/agents/deepseek-harness.png"),
    ("app_claude", "public/assets/agents/claude-code.png", "CC-BY-4.0 (selfhst/icons)",
     "Generated by this script from the selfhst/icons `claude` starburst "
     "(brand terracotta #D97757 on transparent) into "
     "public/assets/agents/claude-code.png; mirrored here at 512x512"),
    ("app_orca", "public/assets/agents/orca.png", "personal-use-only",
     "Copied from public/assets/agents/orca.png"),
    ("app_vscode", "public/assets/agents/vscode.png", "personal-use-only",
     "Copied from public/assets/agents/vscode.png"),
    ("app_blender", "public/assets/agents/blender.png", "personal-use-only",
     "Copied from public/assets/agents/blender.png"),
    ("app_figma", "public/assets/agents/figma.png", "personal-use-only",
     "Copied from public/assets/agents/figma.png"),
    ("app_github_desktop", "public/assets/agents/github-desktop.png", "personal-use-only",
     "Copied from public/assets/agents/github-desktop.png"),
    ("app_comet", "public/assets/agents/comet.png", "personal-use-only",
     "Copied from public/assets/agents/comet.png"),
    ("signal_neutral", "public/assets/artwork/signal_neutral.png", "owner-created (public_ok)",
     "Copied from public/assets/artwork/signal_neutral.png"),
]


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


def _rel_luminance(rgb: tuple[int, int, int]) -> float:
    def channel(c: int) -> float:
        s = c / 255.0
        return s / 12.92 if s <= 0.03928 else ((s + 0.055) / 1.055) ** 2.4

    r, g, b = rgb
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def _contrast_vs_dark(rgb: tuple[int, int, int]) -> float:
    return (_rel_luminance(rgb) + 0.05) / (_rel_luminance(DARK_BG) + 0.05)


def _opaque_stats(data: bytes) -> tuple[float, tuple[int, int, int], float, float] | None:
    """(dominant share, dominant color, mean contrast vs #1E1F22, light share).

    Computed on a 128px downscale for speed; returns None for blank images.
    """
    try:
        with Image.open(io.BytesIO(data)) as im:
            im.load()
            small = im.convert("RGBA").resize((128, 128))
    except Exception:
        return None
    opaque = [(r, g, b) for (r, g, b, a) in small.getdata() if a > 128]
    if not opaque:
        return None
    from collections import Counter

    dominant, dominant_count = Counter(opaque).most_common(1)[0]
    mean_rgb = (
        sum(p[0] for p in opaque) / len(opaque),
        sum(p[1] for p in opaque) / len(opaque),
        sum(p[2] for p in opaque) / len(opaque),
    )
    mean_contrast = (_rel_luminance(mean_rgb) + 0.05) / (_rel_luminance(DARK_BG) + 0.05)
    light_share = sum(1 for p in opaque if _rel_luminance(p) > 0.35) / len(opaque)
    return dominant_count / len(opaque), dominant, mean_contrast, light_share


def maybe_recolor_silhouette(data: bytes, app_id: str) -> bytes:
    """Recolor uniform-black silhouette icons for dark Discord backgrounds.

    A silhouette is >90% one dark color among opaque pixels. Brand hex is
    used when its contrast against #1E1F22 is >= 2.5, else #EDEDED.
    """
    stats = _opaque_stats(data)
    if stats is None:
        return data
    share, dominant, _mean_contrast, _light = stats
    if share <= 0.90 or max(dominant) >= 40:
        return data
    brand = BRAND_FILL.get(app_id)
    fill = brand if (brand is not None and _contrast_vs_dark(brand) >= 2.5) else (237, 237, 237)
    filled = fill_solid(data, fill)
    return filled if filled is not None else data


def check_contrast(data: bytes, app_id: str) -> None:
    """Record a build failure for invisible monochrome-black icons.

    Dark-tile icons (a dominant dark tile plus light glyph detail) are
    exempt from the mean-contrast check; uniform-black silhouettes are not.
    """
    stats = _opaque_stats(data)
    if stats is None:
        CONTRAST_FAILURES.append(f"{app_id}: blank/fully transparent icon")
        return
    share, dominant, mean_contrast, light_share = stats
    if share > 0.90 and max(dominant) < 40:
        CONTRAST_FAILURES.append(
            f"{app_id}: uniform-black silhouette (invisible on #1E1F22)"
        )
        return
    if mean_contrast < 1.05 and light_share < 0.02:
        CONTRAST_FAILURES.append(
            f"{app_id}: mean contrast {mean_contrast:.2f} < 1.05 against #1E1F22 (non-tile)"
        )


def write_list_copy(data512: bytes, app_id: str) -> dict:
    """Write the downscaled 128x128 Applications-list copy for a Tier-2 icon."""
    with Image.open(io.BytesIO(data512)) as im:
        im.load()
        small = im.convert("RGBA").resize(
            (LIST_SIZE, LIST_SIZE), getattr(Image, "Resampling", Image).LANCZOS
        )
    buf = io.BytesIO()
    small.save(buf, format="PNG", optimize=True)
    data = buf.getvalue()
    LIST_DIR.mkdir(parents=True, exist_ok=True)
    (LIST_DIR / f"{app_id}.png").write_bytes(data)
    return {
        "listFile": f"public/assets/icons/{app_id}.png",
        "listWidth": LIST_SIZE,
        "listHeight": LIST_SIZE,
        "listBytes": len(data),
    }


def write_claude_agents_icon(data512: bytes) -> None:
    """Write the bundled UI icon (public/assets/agents/claude-code.png, 256px).

    The Tier-1 `app_claude` mirror is normalized from this file by
    build_tier1_local(), which runs after Tier-2 in main(), so regenerating
    claude-desktop here keeps the agents icon, the 128px list copy, and both
    512px Discord icons in sync. Transparent starburst, ~8px padding.
    """
    with Image.open(io.BytesIO(data512)) as im:
        im.load()
        img = im.convert("RGBA")
    bbox = img.getchannel("A").getbbox()
    if bbox is not None and bbox != (0, 0, img.width, img.height):
        img = img.crop(bbox)
    pad = 8
    scale = min(
        (CLAUDE_AGENTS_SIZE - 2 * pad) / img.width,
        (CLAUDE_AGENTS_SIZE - 2 * pad) / img.height,
    )
    new_w = max(1, round(img.width * scale))
    new_h = max(1, round(img.height * scale))
    img = img.resize((new_w, new_h), getattr(Image, "Resampling", Image).LANCZOS)
    canvas = Image.new("RGBA", (CLAUDE_AGENTS_SIZE, CLAUDE_AGENTS_SIZE), (0, 0, 0, 0))
    canvas.alpha_composite(
        img,
        (
            (CLAUDE_AGENTS_SIZE - new_w) // 2,
            (CLAUDE_AGENTS_SIZE - new_h) // 2,
        ),
    )
    AGENTS_DIR.mkdir(parents=True, exist_ok=True)
    canvas.save(CLAUDE_AGENTS_ICON, format="PNG", optimize=True)
    print(f"  [claude-desktop] agents icon -> {CLAUDE_AGENTS_ICON}")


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

    skipped = SKIP_SOURCE_REPOS.get(app_id, set())
    if skipped:
        sources = [s for s in sources if s[0] not in skipped]
    preferred = PREFERRED_SOURCE_REPO.get(app_id)
    if preferred:
        sources.sort(key=lambda s: s[0] != preferred)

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
            data = png
        else:
            if not body.startswith(PNG_MAGIC):
                continue
            data = body

        # Uniform-black silhouettes (monochrome logos from any source)
        # vanish on Discord's dark UI; recolor before normalization.
        data = maybe_recolor_silhouette(data, app_id)
        out = normalize(data)
        if out is None:
            continue  # blank/corrupt source; try next source

        check_contrast(out, app_id)
        out_path = OUT_DIR / f"{app_id}.png"
        out_path.write_bytes(out)
        list_stats = write_list_copy(out, app_id)
        if app_id == "claude-desktop":
            # Keep the bundled agents icon (Tier-1 app_claude source) in sync.
            write_claude_agents_icon(out)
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
            **list_stats,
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


def build_tier1_local(
    only_ids: set[str] | None = None,
) -> tuple[list[dict], list[dict]]:
    """Normalize the tracked Tier-1/neutral repository PNGs into the icon pack."""
    icons: list[dict] = []
    missing: list[dict] = []
    for icon_id, rel_path, license_, provenance in TIER1_LOCAL:
        if only_ids is not None and icon_id not in only_ids:
            continue
        print(f"[{icon_id}] (tier1 local) ...", flush=True)
        source = REPO_ROOT / rel_path
        tried = [rel_path]
        body = source.read_bytes() if source.is_file() else None
        out = None
        if body and body.startswith(PNG_MAGIC):
            out = normalize(body)
        if out is not None:
            check_contrast(out, icon_id)
        if out is None:
            reason = f"Tracked local source missing or unusable: {rel_path}"
            missing.append({"id": icon_id, "reason": reason, "tried": tried})
            stale = OUT_DIR / f"{icon_id}.png"
            if stale.exists():
                stale.unlink()
            print(f"[{icon_id}] MISSING ({reason})")
            continue
        out_path = OUT_DIR / f"{icon_id}.png"
        out_path.write_bytes(out)
        if len(out) > WARN_BYTES:
            print(f"  WARN {icon_id}: {len(out)} bytes (>80KB), written anyway")
        entry = {
            "id": icon_id,
            "file": f"{icon_id}.png",
            "width": CANVAS,
            "height": CANVAS,
            "sha256": hashlib.sha256(out).hexdigest(),
            "bytes": len(out),
            "sourceRepo": "SIGNAL repository (local asset)",
            "sourceUrl": rel_path,
            "license": license_,
            "provenance": provenance,
            "modified": "copied from repository asset; resized and padded to 512x512 PNG",
        }
        icons.append(entry)
        print(f"[{icon_id}] OK {entry['bytes']} bytes <- {rel_path}")
    return icons, missing


def _load_existing_manifest() -> tuple[list[dict], list[dict]]:
    manifest_path = OUT_DIR / "manifest.json"
    if not manifest_path.exists():
        return [], []
    existing = json.loads(manifest_path.read_text(encoding="utf-8"))
    return list(existing.get("icons", [])), list(existing.get("missing", []))


def main() -> int:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    tier1_only = "--tier1-only" in sys.argv[1:]
    only_id: str | None = None
    if "--only" in sys.argv[1:]:
        idx = sys.argv.index("--only")
        if idx + 1 >= len(sys.argv):
            print("ERROR: --only requires an app id")
            return 2
        only_id = sys.argv[idx + 1]
        if only_id not in {app_id for app_id, _ in APPS}:
            print(f"ERROR: --only {only_id!r} is not a Tier-2 app id")
            return 2
    icons: list[dict] = []
    missing: list[dict] = []
    tier1_ids = {entry[0] for entry in TIER1_LOCAL}
    # Tier-1 mirrors rebuilt alongside a Tier-2 --only build.
    only_tier1_ids: set[str] | None = None
    if only_id == "claude-desktop":
        only_tier1_ids = {"app_claude"}

    if only_id:
        # Preserve every other manifest entry; rebuild just this icon (and
        # its Tier-1 mirror, which build_one refreshed via the agents file).
        existing_icons, existing_missing = _load_existing_manifest()
        rebuild_ids = {only_id} | (only_tier1_ids or set())
        icons = [e for e in existing_icons if e.get("id") not in rebuild_ids]
        missing = [e for e in existing_missing if e.get("id") not in rebuild_ids]
        primary = dict(APPS)[only_id]
        print(f"[{only_id}] ...", flush=True)
        entry, miss = build_one(only_id, primary)
        if entry is not None:
            icons.append(entry)
            print(f"[{only_id}] OK {entry['bytes']} bytes <- {entry['sourceRepo']}")
        else:
            missing.append(miss)
            print(f"[{only_id}] MISSING ({miss['reason']})")
    elif tier1_only:
        manifest_path = OUT_DIR / "manifest.json"
        if manifest_path.exists():
            existing = json.loads(manifest_path.read_text(encoding="utf-8"))
            icons = [
                entry for entry in existing.get("icons", [])
                if entry.get("id") not in tier1_ids
            ]
            missing = [
                entry for entry in existing.get("missing", [])
                if entry.get("id") not in tier1_ids
            ]
        else:
            print("WARN: --tier1-only without an existing manifest; Tier-2 entries will be absent")
    else:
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
                stale_list = LIST_DIR / f"{app_id}.png"
                if stale_list.exists():
                    stale_list.unlink()
                print(f"[{app_id}] MISSING ({miss['reason']})")

    if only_id:
        local_icons, local_missing = build_tier1_local(only_tier1_ids or set())
    else:
        local_icons, local_missing = build_tier1_local()
    icons.extend(local_icons)
    missing.extend(local_missing)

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
    print(f"Built: {len(icons)}  Missing: {len(missing)}  "
          f"Total: {len(APPS) + len(TIER1_LOCAL)}")
    print(f"PNG bytes: {png_bytes} ({png_bytes / 1024:.1f} KB); "
          f"folder total: {folder_bytes / 1024:.1f} KB")
    big = [e for e in icons if e["bytes"] > WARN_BYTES]
    if big:
        print("Outliers >80KB: " + ", ".join(
            f"{e['id']}={e['bytes']}" for e in big))
    print(f"Manifest: {manifest_path}")
    if LIST_DIR.is_dir():
        list_files = [p for p in LIST_DIR.iterdir() if p.is_file()]
        list_bytes = sum(p.stat().st_size for p in list_files)
        print(f"List icons (128px): {len(list_files)} files, {list_bytes} bytes")
    if CONTRAST_FAILURES:
        print("Contrast assertion failures:")
        for failure in CONTRAST_FAILURES:
            print(f"  FAIL {failure}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
