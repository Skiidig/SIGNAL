"""Generate SIGNAL brand concept comparison sheet (design/brand-concepts.html).

Defines three distinct, non-waveform geometric brand marks on a 32x32 grid:
  - Concept A: Optical Aperture / S-Beacon
  - Concept B: Split-Prism Relay
  - Concept C: Directional Broadcast Crosshair

Run: python design/brand-concepts.py
"""

from pathlib import Path

OUT_HTML = Path(__file__).resolve().parent / "brand-concepts.html"

CONCEPTS = [
    {
        "id": "A",
        "name": "Optical Aperture / S-Beacon",
        "subtitle": "Interlocking geometric arcs forming an asymmetric S-path around a centered copper focal node.",
        "svg_inner": """
      <path d="M22.18 10.54A6.4 6.4 0 0 0 9.6 12.2C9.6 14.5 11.2 16.0 13.0 16.0" fill="none" stroke="var(--mark-fg, #e7e5e0)" stroke-width="2.9" stroke-linecap="butt"/>
      <path d="M9.82 21.46A6.4 6.4 0 0 0 22.4 19.8C22.4 17.5 20.8 16.0 19.0 16.0" fill="none" stroke="var(--mark-fg, #e7e5e0)" stroke-width="2.9" stroke-linecap="butt"/>
      <circle cx="16" cy="16" r="2.6" fill="var(--mark-accent, #d8a05b)"/>
    """,
    },
    {
        "id": "B",
        "name": "Split-Prism Relay",
        "subtitle": "Two chamfered geometric prisms in an offset diagonal step with a copper active output bevel.",
        "svg_inner": """
      <!-- Upper-left input prism -->
      <polygon points="7.5,10.5 10.5,7.5 19.5,7.5 19.5,12.0 15.5,16.0 7.5,16.0" fill="var(--mark-fg, #e7e5e0)"/>
      <!-- Lower-right relay prism -->
      <polygon points="16.5,16.0 24.5,16.0 24.5,21.5 21.5,24.5 12.5,24.5 12.5,20.0" fill="var(--mark-fg, #e7e5e0)"/>
      <!-- Copper chamfered active output bevel -->
      <polygon points="21.0,7.5 24.5,7.5 24.5,13.5 21.0,13.5" fill="var(--mark-accent, #d8a05b)"/>
    """,
    },
    {
        "id": "C",
        "name": "Directional Broadcast Crosshair",
        "subtitle": "Precision geometric housing with an off-center solid copper core and two structural directional arcs.",
        "svg_inner": """
      <!-- Off-center copper core -->
      <circle cx="11.2" cy="20.8" r="3.1" fill="var(--mark-accent, #d8a05b)"/>
      <!-- Inner directional quadrant arc -->
      <path d="M11.2 13.0A7.8 7.8 0 0 1 19.0 20.8" fill="none" stroke="var(--mark-fg, #e7e5e0)" stroke-width="2.8" stroke-linecap="butt"/>
      <!-- Outer directional quadrant arc -->
      <path d="M11.2 8.0A12.8 12.8 0 0 1 24.0 20.8" fill="none" stroke="var(--mark-fg, #e7e5e0)" stroke-width="2.8" stroke-linecap="butt"/>
      <!-- Precision crosshair ticks -->
      <rect x="7.5" y="7.5" width="2.2" height="2.2" fill="var(--mark-fg, #e7e5e0)" fill-opacity="0.45"/>
      <rect x="22.3" y="22.3" width="2.2" height="2.2" fill="var(--mark-fg, #e7e5e0)" fill-opacity="0.45"/>
    """,
    },
]

SIZES = [16, 24, 32, 48, 64, 128, 256]


def render_app_svg(svg_inner: str, size: int, uid: str) -> str:
    return f"""<svg width="{size}" height="{size}" viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
  <rect x="1.75" y="1.75" width="28.5" height="28.5" rx="6.5" fill="#0c0d10" stroke="#2b2e34" stroke-width="1.2"/>
  <g>{svg_inner}</g>
</svg>"""


def render_tray_svg(svg_inner: str, size: int, fg: str, accent: str) -> str:
    return f"""<svg width="{size}" height="{size}" viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg" style="--mark-fg:{fg};--mark-accent:{accent}" aria-hidden="true">
  <g transform="translate(-3.2, -3.2) scale(1.2)">{svg_inner}</g>
</svg>"""


def build_html() -> str:
    sections = []
    for c in CONCEPTS:
        dark_sizes = "".join(
            f'<div class="swatch"><div class="swatch-box dark">{render_app_svg(c["svg_inner"], s, f"{c["id"]}-d-{s}")}</div><span>{s}px</span></div>'
            for s in SIZES
        )
        light_sizes = "".join(
            f'<div class="swatch"><div class="swatch-box light">{render_app_svg(c["svg_inner"], s, f"{c["id"]}-l-{s}")}</div><span>{s}px</span></div>'
            for s in SIZES
        )
        tray_html = f"""
        <div class="tray-strip">
          <div class="tray-pill dark-bar">
            <span class="tray-label">Dark taskbar · Brand</span>
            {render_tray_svg(c["svg_inner"], 16, "#e7e5e0", "#d8a05b")}
            {render_tray_svg(c["svg_inner"], 24, "#e7e5e0", "#d8a05b")}
            {render_tray_svg(c["svg_inner"], 32, "#e7e5e0", "#d8a05b")}
          </div>
          <div class="tray-pill light-bar">
            <span class="tray-label">Light taskbar · Brand</span>
            {render_tray_svg(c["svg_inner"], 16, "#16181d", "#b57428")}
            {render_tray_svg(c["svg_inner"], 24, "#16181d", "#b57428")}
            {render_tray_svg(c["svg_inner"], 32, "#16181d", "#b57428")}
          </div>
          <div class="tray-pill dark-bar">
            <span class="tray-label">Dark · Mono</span>
            {render_tray_svg(c["svg_inner"], 16, "#ffffff", "#ffffff")}
            {render_tray_svg(c["svg_inner"], 24, "#ffffff", "#ffffff")}
          </div>
          <div class="tray-pill light-bar">
            <span class="tray-label">Light · Mono</span>
            {render_tray_svg(c["svg_inner"], 16, "#111318", "#111318")}
            {render_tray_svg(c["svg_inner"], 24, "#111318", "#111318")}
          </div>
        </div>
        """
        sections.append(f"""
        <section class="concept">
          <header class="concept-head">
            <span class="concept-tag">Concept {c["id"]}</span>
            <h2>{c["name"]}</h2>
            <p>{c["subtitle"]}</p>
          </header>
          <div class="surface-block">
            <div class="surface-label">Dark surface (#0a0b0d)</div>
            <div class="swatch-row dark-bg">{dark_sizes}</div>
          </div>
          <div class="surface-block">
            <div class="surface-label">Light taskbar (#e8eaed)</div>
            <div class="swatch-row light-bg">{light_sizes}</div>
          </div>
          <div class="surface-block">
            <div class="surface-label">Tray / Monochrome / High-Contrast (16px, 24px, 32px)</div>
            {tray_html}
          </div>
        </section>
        """)

    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>SIGNAL — Brand Mark Concepts (SIG-010)</title>
<style>
  :root {{
    color-scheme: dark;
    --bg: #08090b;
    --surface: #111317;
    --border: #242830;
    --text: #ecedee;
    --muted: #8b949e;
    --copper: #d8a05b;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    padding: 32px 36px;
    background: var(--bg);
    color: var(--text);
    font: 400 13px/1.45 "Segoe UI", system-ui, sans-serif;
  }}
  .page-head {{
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    border-bottom: 1px solid var(--border);
    padding-bottom: 16px;
    margin-bottom: 24px;
  }}
  .page-head h1 {{
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    letter-spacing: 0.04em;
  }}
  .page-head p {{
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }}
  .grid {{
    display: flex;
    flex-direction: column;
    gap: 28px;
  }}
  .concept {{
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 20px 22px;
  }}
  .concept-head {{
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin-bottom: 16px;
    flex-wrap: wrap;
  }}
  .concept-tag {{
    font: 600 11px/1 "Cascadia Mono", Consolas, monospace;
    color: var(--copper);
    border: 1px solid rgba(216, 160, 91, 0.4);
    padding: 4px 8px;
    border-radius: 4px;
    text-transform: uppercase;
  }}
  .concept-head h2 {{
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }}
  .concept-head p {{
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }}
  .surface-block {{
    margin-top: 12px;
  }}
  .surface-label {{
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--muted);
    margin-bottom: 6px;
  }}
  .swatch-row {{
    display: flex;
    align-items: flex-end;
    gap: 20px;
    padding: 16px 20px;
    border-radius: 6px;
    border: 1px solid var(--border);
    flex-wrap: wrap;
  }}
  .dark-bg {{ background: #0a0b0d; }}
  .light-bg {{ background: #e8eaed; color: #1f2328; border-color: #cfd3d9; }}
  .swatch {{
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }}
  .swatch span {{
    font: 500 10.5px/1 "Cascadia Mono", Consolas, monospace;
    opacity: 0.78;
  }}
  .swatch-box {{
    display: grid;
    place-items: center;
  }}
  .tray-strip {{
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }}
  .tray-pill {{
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 6px;
    border: 1px solid var(--border);
  }}
  .dark-bar {{ background: #0a0b0d; color: #c9d1d9; }}
  .light-bar {{ background: #e8eaed; color: #1f2328; border-color: #cfd3d9; }}
  .tray-label {{
    font-size: 11px;
    font-weight: 500;
    margin-right: 4px;
  }}
</style>
</head>
<body>
  <header class="page-head">
    <h1>SIGNAL — Brand Mark Concepts (SIG-010)</h1>
    <p>Palette: #0c0d10 · #2b2e34 · #e7e5e0 · #d8a05b · Sizes: 16px–256px</p>
  </header>
  <main class="grid">
    {"".join(sections)}
  </main>
</body>
</html>
"""


def main() -> None:
    OUT_HTML.write_text(build_html(), encoding="utf-8")
    print(f"wrote {OUT_HTML}")


if __name__ == "__main__":
    main()
