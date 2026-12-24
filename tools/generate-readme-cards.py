#!/usr/bin/env python3
"""
Flowstrap Windows Launcher README SVG Card Generator.

- Pulls live repository stats (stars, forks) and latest release/tag from the
  GitHub REST API, falling back to local package.json when --offline is passed.
- Zero third-party Python dependencies (standard library only).
- Follows Flowstrap Material 3 Expressive (M3E) + Monet (#00AEC9) guidelines:
  pure solid tonal layers, zero gradients, zero glow, zero 1px decorative card
  borders, authentic Flowstrap emblem paths and dark/light color polarity.
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.request

TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
ROOT_DIR = os.path.dirname(TOOLS_DIR)
ASSETS_DIR = os.path.join(ROOT_DIR, "docs", "assets", "readme")
PKG_JSON = os.path.join(ROOT_DIR, "package.json")

FONT_SANS = "'Inter', 'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei', 'Segoe UI', sans-serif"
FONT_MONO = "'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"

# Authentic Flowstrap brand geometry from public/brand/flowstrap-{dark,light}.svg
FLOW_BAND = (
    "M -140 -8 L -140 -106 A 34 34 0 0 1 -106 -140 L 106 -140 "
    "A 34 34 0 0 1 140 -106 L 140 -38 Q 140 -26 128 -26 "
    "C 92 -26 86 12 56 12 Q 45 12 45 0 L 45 -35 A 10 10 0 0 0 35 -45 "
    "L -35 -45 A 10 10 0 0 0 -45 -35 Q -45 -34 -56 -34 "
    "C -86 -34 -92 4 -128 4 Q -140 4 -140 -8 Z"
)
FLOW_CREST = (
    "M -148 -68 C -104 -68 -86 -108 -34 -108 "
    "C 26 -108 62 -76 148 -78 L 148 -148 L -148 -148 Z"
)

THEMES = {
    "dark": {
        "surface": "#161E21",
        "surface_high": "#202A2E",
        "surface_highest": "#2B373C",
        "mini_bg": "#0F1517",
        "key_base": "#12191B",
        "key_face": "#2B373C",
        "on_bg": "#E1E5E7",
        "on_var": "#B8C4C8",
        "muted": "#839196",
        "primary": "#5CD5EE",
        "on_primary": "#003640",
        "primary_c": "#004D5C",
        "primary_c_deep": "#003B47",
        "on_primary_c": "#B8EEFF",
        "on_primary_sub": "#8AD2E6",
        "secondary": "#B2CBD2",
        "secondary_c": "#283F46",
        "secondary_badge": "#1E3238",
        "on_secondary_c": "#D2EAF1",
        "on_secondary_sub": "#9EBBC4",
        "tertiary": "#C2C4ED",
        "tertiary_c": "#383C5E",
        "tertiary_pill": "#2A2E4B",
        "on_tertiary_c": "#E3E4FF",
        "on_tertiary_sub": "#BFC1E6",
        "logo_outer": "#003640",
        "logo_inner": "#004957",
        "logo_up": "#5CD5EE",
        "logo_up_crest": "#32C1DF",
        "logo_lo": "#B5EBFF",
        "logo_lo_crest": "#8CE2FA",
        "swatches": ["#5CD5EE", "#8DD4B4", "#C2C4ED", "#E5A487"],
        "live_dot": "#6EE0A8",
    },
    "light": {
        "surface": "#EDF4F6",
        "surface_high": "#DFECEF",
        "surface_highest": "#CFE2E7",
        "mini_bg": "#F9FDFE",
        "key_base": "#C5DAE0",
        "key_face": "#F7FBFC",
        "on_bg": "#141D1F",
        "on_var": "#3E4B4F",
        "muted": "#5E6E73",
        "primary": "#00687B",
        "on_primary": "#FFFFFF",
        "primary_c": "#BCEEFF",
        "primary_c_deep": "#9BE2FA",
        "on_primary_c": "#001F26",
        "on_primary_sub": "#0E4A59",
        "secondary": "#466067",
        "secondary_c": "#CFE5EC",
        "secondary_badge": "#BCD8E1",
        "on_secondary_c": "#0A2229",
        "on_secondary_sub": "#345058",
        "tertiary": "#52567E",
        "tertiary_c": "#DFE1FF",
        "tertiary_pill": "#CFD2FA",
        "on_tertiary_c": "#15193C",
        "on_tertiary_sub": "#3D426B",
        "logo_outer": "#B5EBFF",
        "logo_inner": "#D9F5FF",
        "logo_up": "#00687B",
        "logo_up_crest": "#0089A3",
        "logo_lo": "#009CB8",
        "logo_lo_crest": "#2FC0DE",
        "swatches": ["#007B91", "#2B7A5B", "#52567E", "#B35D40"],
        "live_dot": "#1C8A56",
    },
}

ICONS = {
    "desktop": '<rect x="2" y="3" width="20" height="14" rx="2.5"/><path d="M8 21h8M12 17v4"/>',
    "code": '<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/>',
    "palette": '<circle cx="13.5" cy="6.5" r=".8" fill="currentColor" stroke="none"/><circle cx="17.5" cy="10.5" r=".8" fill="currentColor" stroke="none"/><circle cx="8.5" cy="7.5" r=".8" fill="currentColor" stroke="none"/><circle cx="6.5" cy="12.5" r=".8" fill="currentColor" stroke="none"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.93 0 1.65-.75 1.65-1.69 0-.44-.18-.84-.44-1.12-.29-.29-.44-.65-.44-1.13a1.64 1.64 0 0 1 1.67-1.67h2c3.05 0 5.56-2.5 5.56-5.55C21.97 6.01 17.46 2 12 2z"/>',
    "users": '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M16 11.2a3.5 3.5 0 1 0 0-6.4M21.5 20a6.5 6.5 0 0 0-4-6"/>',
    "overlay": '<rect x="3" y="4" width="18" height="16" rx="4"/><path d="M8 9h8M9 15h.01M15 15h.01M12 15h.01"/>',
    "puzzle": '<path d="M19.44 7.85c-.05.32.06.65.29.88l1.57 1.57c.47.47.7 1.09.7 1.7s-.23 1.23-.7 1.7l-1.61 1.61a.98.98 0 0 1-.84.28c-.47-.07-.8-.48-.97-.93a2.5 2.5 0 1 0-3.21 3.21c.45.17.85.5.93.97a.98.98 0 0 1-.28.84l-1.61 1.61c-.47.47-1.09.71-1.7.71s-1.23-.24-1.7-.71l-1.57-1.57a1.03 1.03 0 0 0-.88-.29c-.49.07-.84.5-1.02.97a2.5 2.5 0 1 1-3.24-3.24c.46-.18.89-.53.97-1.02a1.03 1.03 0 0 0-.29-.88L2.7 13.7A2.4 2.4 0 0 1 2 12c0-.62.24-1.23.7-1.7l1.53-1.53c.24-.24.58-.35.92-.3.52.08.88.53 1.07 1.01a2.5 2.5 0 1 0 3.26-3.26c-.48-.2-.93-.56-1.01-1.07-.05-.34.06-.68.3-.92L10.3 2.7A2.4 2.4 0 0 1 12 2c.62 0 1.23.24 1.7.7l1.57 1.57c.23.23.56.34.88.29.49-.07.84-.5 1.02-.97a2.5 2.5 0 1 1 3.24 3.24c-.46.18-.89.53-.97 1.02Z"/>',
    "radio": '<circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49m-8.48-.01a6 6 0 0 1 0-8.49m11.31-2.82a10 10 0 0 1 0 14.14m-14.14 0a10 10 0 0 1 0-14.14"/>',
    "keyboard": '<rect x="2" y="5" width="20" height="14" rx="3"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 13h.01M18 13h.01M9 15h6"/>',
    "tag": '<path d="M12 2H2v10l9.29 9.29a1 1 0 0 0 1.42 0l7.58-7.58a1 1 0 0 0 0-1.42L12 2Z"/><circle cx="7.5" cy="7.5" r="1.4" fill="currentColor" stroke="none"/>',
    "lock": '<rect x="5" y="11" width="14" height="10" rx="2.5"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
    "star": '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>',
    "fork": '<circle cx="12" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><circle cx="18" cy="6" r="3"/><path d="M18 9v2a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V9M12 12v3"/>',
    "pkg": '<path d="m7.5 4.27 9 5.15"/><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5M12 22V12"/>',
}


def esc(v):
    return str(v).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def format_count(n):
    n = int(n)
    if n >= 1000:
        return f"{n / 1000:.1f}k"
    return str(n)


def http_json(url, token):
    req = urllib.request.Request(
        url,
        headers={
            "User-Agent": "Flowstrap-Readme-Card-Generator/1.0",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=20) as resp:
        return json.loads(resp.read().decode("utf-8"))


def read_local_version():
    if os.path.exists(PKG_JSON):
        with open(PKG_JSON, "r", encoding="utf-8") as f:
            pkg = json.load(f)
            raw = str(pkg.get("version") or "").strip()
            if raw:
                return raw if raw.startswith("v") else f"v{raw}"
    return "v0.1.0"


def fetch_repo_data(repo, token, offline):
    version = read_local_version()
    stars = 0
    forks = 0

    if not offline:
        try:
            info = http_json(f"https://api.github.com/repos/{repo}", token)
            stars = int(info.get("stargazers_count") or 0)
            forks = int(info.get("forks_count") or 0)
        except Exception as exc:
            print(f"[warn] Failed to fetch repo info for {repo}: {exc}", file=sys.stderr)

        try:
            releases = http_json(f"https://api.github.com/repos/{repo}/releases?per_page=5", token)
            for rel in releases:
                if not rel.get("draft") and rel.get("tag_name"):
                    version = str(rel["tag_name"]).strip()
                    break
        except Exception as exc:
            print(f"[warn] Failed to fetch releases for {repo}: {exc}", file=sys.stderr)

    low = version.lower()
    if "daily" in low:
        channel = "Daily"
    elif "alpha" in low or "beta" in low or "rc" in low:
        channel = "Alpha"
    else:
        channel = "Stable"

    return {
        "version": version,
        "stars": format_count(stars),
        "forks": format_count(forks),
        "channel": channel,
    }


def asym_rect_path(x, y, w, h, tl, tr, br, bl):
    return (
        f"M {x + tl} {y} "
        f"L {x + w - tr} {y} "
        f"A {tr} {tr} 0 0 1 {x + w} {y + tr} "
        f"L {x + w} {y + h - br} "
        f"A {br} {br} 0 0 1 {x + w - br} {y + h} "
        f"L {x + bl} {y + h} "
        f"A {bl} {bl} 0 0 1 {x} {y + h - bl} "
        f"L {x} {y + tl} "
        f"A {tl} {tl} 0 0 1 {x + tl} {y} Z"
    )


def asym_rect(x, y, w, h, tl, tr, br, bl, fill, extra=""):
    return f'<path d="{asym_rect_path(x, y, w, h, tl, tr, br, bl)}" fill="{fill}" {extra}/>'


def icon_svg(name, x, y, size, color, stroke_width=2.0):
    scale = size / 24.0
    return (
        f'<g transform="translate({x} {y}) scale({scale:.4f})" '
        f'fill="none" stroke="{color}" stroke-width="{stroke_width}" '
        f'stroke-linecap="round" stroke-linejoin="round" color="{color}">'
        f'{ICONS[name]}</g>'
    )


def cookie_shape(cx, cy, r, fill, rotate=14):
    side = r * 1.54
    half = side / 2.0
    rx = side * 0.272
    return (
        f'<g transform="translate({cx} {cy}) rotate({rotate})" fill="{fill}">'
        f'<rect x="{-half:.2f}" y="{-half:.2f}" width="{side:.2f}" height="{side:.2f}" rx="{rx:.2f}"/>'
        f'<rect x="{-half:.2f}" y="{-half:.2f}" width="{side:.2f}" height="{side:.2f}" rx="{rx:.2f}" transform="rotate(45)"/>'
        f'</g>'
    )


def flowstrap_emblem(cx, cy, size, t, uid):
    scale = size / 512.0
    return f'''<g transform="translate({cx - size/2:.2f} {cy - size/2:.2f}) scale({scale:.5f})">
      <g transform="translate(256 256) rotate(14)" fill="{t['logo_outer']}">
        <rect x="-198" y="-198" width="396" height="396" rx="108"/>
        <rect x="-198" y="-198" width="396" height="396" rx="108" transform="rotate(45)"/>
      </g>
      <g transform="translate(256 256) rotate(14)" fill="{t['logo_inner']}">
        <rect x="-166" y="-166" width="332" height="332" rx="90"/>
        <rect x="-166" y="-166" width="332" height="332" rx="90" transform="rotate(45)"/>
      </g>
      <g transform="translate(256 256) rotate(14) scale(0.96)">
        <g clip-path="url(#upper-clip-{uid})">
          <rect x="-150" y="-150" width="300" height="300" fill="{t['logo_up']}"/>
          <use href="#flow-crest-{uid}" fill="{t['logo_up_crest']}"/>
        </g>
        <g clip-path="url(#lower-clip-{uid})">
          <rect x="-150" y="-150" width="300" height="300" fill="{t['logo_lo']}"/>
          <use href="#flow-crest-{uid}" transform="rotate(180)" fill="{t['logo_lo_crest']}"/>
        </g>
      </g>
    </g>'''


def render_hero(t, theme_name, data):
    version = esc(data["version"])
    ver_w = max(84, min(168, len(data["version"]) * 8 + 26))
    lic_x = 98 + ver_w + 8
    sw = t["swatches"]
    uid = f"h-{theme_name}"
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="840" height="296" viewBox="0 0 840 296" fill="none">
  <defs>
    <path id="flow-band-{uid}" d="{FLOW_BAND}"/>
    <path id="flow-crest-{uid}" d="{FLOW_CREST}"/>
    <clipPath id="upper-clip-{uid}"><use href="#flow-band-{uid}"/></clipPath>
    <clipPath id="lower-clip-{uid}"><use href="#flow-band-{uid}" transform="rotate(180)"/></clipPath>
    <clipPath id="left-hero-clip-{uid}">
      <path d="{asym_rect_path(0, 0, 504, 296, 28, 16, 16, 28)}"/>
    </clipPath>
  </defs>

  <!-- Left Editorial Panel -->
  {asym_rect(0, 0, 504, 296, 28, 16, 16, 28, t['surface'])}
  <g clip-path="url(#left-hero-clip-{uid})">
    {cookie_shape(466, 36, 92, t['surface_high'], rotate=18)}
  </g>

  <!-- Brand Mark + Version / License Pills -->
  {flowstrap_emblem(56, 56, 62, t, uid)}
  <rect x="98" y="42" width="{ver_w}" height="28" rx="14" fill="{t['primary_c']}"/>
  <text x="{98 + ver_w / 2:.1f}" y="60.5" text-anchor="middle" fill="{t['on_primary_c']}" font-family="{FONT_MONO}" font-size="12" font-weight="600">{version}</text>
  <rect x="{lic_x}" y="42" width="86" height="28" rx="14" fill="{t['surface_high']}"/>
  <text x="{lic_x + 43}" y="60.5" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_MONO}" font-size="12" font-weight="600">GPL-3.0</text>

  <!-- Display Title -->
  <text x="28" y="146" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="44" font-weight="800" letter-spacing="-0.8">Flowstrap</text>
  <text x="28" y="182" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="17" font-weight="500">Windows 桌面端 Roblox 启动器</text>

  <!-- M3E Connected Button Group (Asymmetric Segment Corners) -->
  {asym_rect(28, 224, 156, 42, 21, 6, 6, 21, t['primary_c'])}
  {icon_svg("desktop", 43, 237, 16, t['on_primary_c'], 2.1)}
  <text x="66" y="250" fill="{t['on_primary_c']}" font-family="{FONT_SANS}" font-size="13" font-weight="600">Windows 10 / 11</text>

  {asym_rect(187, 224, 132, 42, 6, 6, 6, 6, t['tertiary_c'])}
  {icon_svg("code", 201, 237, 16, t['on_tertiary_c'], 2.1)}
  <text x="223" y="250" fill="{t['on_tertiary_c']}" font-family="{FONT_SANS}" font-size="13" font-weight="600">Tauri 2 · Rust</text>

  {asym_rect(322, 224, 154, 42, 6, 21, 21, 6, t['secondary_c'])}
  {icon_svg("palette", 336, 237, 16, t['on_secondary_c'], 2.1)}
  <text x="358" y="250" fill="{t['on_secondary_c']}" font-family="{FONT_SANS}" font-size="13" font-weight="600">M3E 莫奈动态色</text>

  <!-- Right Desktop UI Stage Panel -->
  {asym_rect(518, 0, 322, 296, 16, 28, 28, 16, t['primary_c'])}

  <!-- Stylized Desktop App Window Mockup -->
  <rect x="536" y="20" width="286" height="202" rx="18" fill="{t['mini_bg']}"/>

  <!-- Mini Window Top Chrome -->
  {flowstrap_emblem(558, 38, 18, t, uid)}
  <text x="573" y="42" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="11" font-weight="700">Flowstrap</text>
  <rect x="716" y="29" width="56" height="18" rx="9" fill="{t['surface_high']}"/>
  <circle cx="727" cy="38" r="3.2" fill="{t['live_dot']}"/>
  <text x="736" y="41.5" fill="{t['on_var']}" font-family="{FONT_MONO}" font-size="9.5" font-weight="600">LIVE</text>
  <circle cx="786" cy="38" r="4" fill="{t['surface_highest']}"/>
  <circle cx="800" cy="38" r="4" fill="{t['surface_highest']}"/>

  <!-- Mini Left Navigation Rail -->
  <rect x="546" y="56" width="52" height="156" rx="12" fill="{t['surface']}"/>
  <rect x="553" y="64" width="38" height="22" rx="11" fill="{t['primary_c']}"/>
  <rect x="564" y="72" width="16" height="6" rx="3" fill="{t['on_primary_c']}"/>
  <rect x="559" y="96" width="26" height="6" rx="3" fill="{t['surface_highest']}"/>
  <rect x="559" y="114" width="26" height="6" rx="3" fill="{t['surface_highest']}"/>
  <rect x="559" y="132" width="26" height="6" rx="3" fill="{t['surface_highest']}"/>
  <rect x="559" y="150" width="26" height="6" rx="3" fill="{t['surface_highest']}"/>
  <circle cx="572" cy="194" r="7" fill="{t['surface_high']}"/>

  <!-- Mini Main Bento Workspace -->
  <rect x="606" y="56" width="206" height="54" rx="13" fill="{t['surface']}"/>
  <circle cx="628" cy="83" r="13" fill="{t['tertiary_c']}"/>
  <circle cx="628" cy="80" r="4.5" fill="{t['on_tertiary_c']}"/>
  <path d="M 620 91 A 9 9 0 0 1 636 91" fill="{t['on_tertiary_c']}"/>
  <rect x="650" y="72" width="66" height="8" rx="4" fill="{t['on_bg']}" opacity="0.88"/>
  <rect x="650" y="86" width="44" height="6" rx="3" fill="{t['muted']}" opacity="0.7"/>
  <rect x="756" y="72" width="46" height="22" rx="11" fill="{t['primary_c']}"/>
  <text x="779" y="86.5" text-anchor="middle" fill="{t['on_primary_c']}" font-family="{FONT_SANS}" font-size="9.5" font-weight="700">账号</text>

  <!-- Two Mini Feature Tiles -->
  <rect x="606" y="118" width="99" height="50" rx="13" fill="{t['surface_high']}"/>
  <text x="618" y="138" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="10.5" font-weight="700">Mods</text>
  <rect x="618" y="147" width="46" height="6" rx="3" fill="{t['primary']}" opacity="0.75"/>
  <rect x="670" y="147" width="22" height="6" rx="3" fill="{t['surface_highest']}"/>

  <rect x="713" y="118" width="99" height="50" rx="13" fill="{t['tertiary_c']}"/>
  <text x="725" y="138" fill="{t['on_tertiary_c']}" font-family="{FONT_SANS}" font-size="10.5" font-weight="700">FastFlags</text>
  <rect x="725" y="147" width="52" height="6" rx="3" fill="{t['on_tertiary_c']}" opacity="0.55"/>

  <!-- Mini Floating Action Dock -->
  {asym_rect(606, 178, 86, 32, 16, 6, 6, 16, t['surface_high'])}
  <text x="649" y="198" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="10.5" font-weight="600">保存配置</text>
  {asym_rect(695, 178, 117, 32, 6, 16, 16, 6, t['primary'])}
  <polygon points="719,189 719,199 727,194" fill="{t['on_primary']}"/>
  <text x="762" y="198" text-anchor="middle" fill="{t['on_primary']}" font-family="{FONT_SANS}" font-size="11" font-weight="700">启动游戏</text>

  <!-- Bottom Dynamic Island + Monet Swatch Strip -->
  <rect x="536" y="234" width="286" height="42" rx="21" fill="{t['mini_bg']}"/>
  <rect x="546" y="243" width="58" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="575" y="259" text-anchor="middle" fill="{t['on_bg']}" font-family="{FONT_MONO}" font-size="10.5" font-weight="700">Alt+F</text>
  <text x="614" y="259.5" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">游戏内叠加层</text>
  <circle cx="754" cy="255" r="6" fill="{sw[0]}"/>
  <circle cx="770" cy="255" r="6" fill="{sw[1]}"/>
  <circle cx="786" cy="255" r="6" fill="{sw[2]}"/>
  <circle cx="802" cy="255" r="6" fill="{sw[3]}"/>
</svg>'''


def render_bento(t):
    sw = t["swatches"]
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="840" height="408" viewBox="0 0 840 408" fill="none">
  <!-- Row 1 Left: Wide Featured Bento (Launch & Multi-Account) -->
  {asym_rect(0, 0, 496, 200, 28, 16, 16, 16, t['surface'])}
  <rect x="24" y="24" width="42" height="42" rx="14" fill="{t['primary_c']}"/>
  {icon_svg("users", 34, 34, 22, t['on_primary_c'], 2.0)}

  <text x="24" y="96" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="21" font-weight="700">启动与多账号</text>
  <text x="24" y="124" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">Player / Studio 渠道切换与历史版本</text>
  <text x="24" y="145" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">官方独立登录与 DPAPI 本地加密</text>

  <rect x="24" y="159" width="98" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="73" y="175" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="11.5" font-weight="600">Place ID 直连</text>
  <rect x="130" y="159" width="86" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="173" y="175" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="11.5" font-weight="600">实验性多开</text>

  <!-- Inline Account Switcher Mini-Widget -->
  <rect x="296" y="20" width="180" height="160" rx="18" fill="{t['surface_high']}"/>
  <rect x="308" y="32" width="156" height="48" rx="13" fill="{t['primary_c']}"/>
  <circle cx="330" cy="56" r="12" fill="{t['primary']}"/>
  <text x="350" y="53" fill="{t['on_primary_c']}" font-family="{FONT_SANS}" font-size="12" font-weight="700">默认账号</text>
  <text x="350" y="68" fill="{t['on_primary_sub']}" font-family="{FONT_MONO}" font-size="10">LIVE</text>
  <rect x="424" y="46" width="30" height="20" rx="10" fill="{t['primary']}"/>
  <text x="439" y="59.5" text-anchor="middle" fill="{t['on_primary']}" font-family="{FONT_SANS}" font-size="9.5" font-weight="700">启用</text>

  <rect x="308" y="88" width="156" height="48" rx="13" fill="{t['surface']}"/>
  <circle cx="330" cy="112" r="12" fill="{t['tertiary_c']}"/>
  <text x="350" y="109" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">备用账号</text>
  <text x="350" y="124" fill="{t['muted']}" font-family="{FONT_MONO}" font-size="10">Studio</text>

  {icon_svg("lock", 316, 149, 14, t['muted'], 2.0)}
  <text x="336" y="160.5" fill="{t['muted']}" font-family="{FONT_SANS}" font-size="11" font-weight="500">Windows DPAPI 本地加密</text>

  <!-- Row 1 Right: Accent Bento (Overlay & Instant Replay) -->
  {asym_rect(510, 0, 330, 200, 16, 28, 16, 16, t['tertiary_c'])}
  <rect x="534" y="24" width="42" height="42" rx="14" fill="{t['tertiary_pill']}"/>
  {icon_svg("overlay", 544, 34, 22, t['on_tertiary_c'], 2.0)}
  <rect x="744" y="31" width="72" height="28" rx="14" fill="{t['tertiary_pill']}"/>
  <text x="780" y="49.5" text-anchor="middle" fill="{t['on_tertiary_c']}" font-family="{FONT_MONO}" font-size="12" font-weight="700">Alt + F</text>

  <text x="534" y="96" fill="{t['on_tertiary_c']}" font-family="{FONT_SANS}" font-size="21" font-weight="700">叠加层与即时回放</text>
  <text x="534" y="124" fill="{t['on_tertiary_sub']}" font-family="{FONT_SANS}" font-size="13.5">房间信息、重连换服、截图与调音量</text>
  <text x="534" y="145" fill="{t['on_tertiary_sub']}" font-family="{FONT_SANS}" font-size="13.5">30 秒即时回放与手动录屏</text>

  <!-- Inline Dynamic Island Capsule -->
  <rect x="534" y="157" width="282" height="28" rx="14" fill="{t['tertiary_pill']}"/>
  <circle cx="550" cy="171" r="4" fill="{t['live_dot']}"/>
  <text x="562" y="175.5" fill="{t['on_tertiary_c']}" font-family="{FONT_SANS}" font-size="11.5" font-weight="600">顶部灵动岛提示</text>
  <rect x="728" y="161" width="82" height="20" rx="10" fill="{t['tertiary_c']}"/>
  <text x="769" y="174.5" text-anchor="middle" fill="{t['on_tertiary_c']}" font-family="{FONT_MONO}" font-size="10.5" font-weight="600">内置 FFmpeg</text>

  <!-- Row 2 Left: Mods & FastFlags -->
  {asym_rect(0, 214, 271, 194, 16, 16, 16, 28, t['surface'])}
  <rect x="24" y="238" width="42" height="42" rx="14" fill="{t['primary_c']}"/>
  {icon_svg("puzzle", 34, 248, 22, t['on_primary_c'], 2.0)}

  <text x="24" y="308" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="20" font-weight="700">Mods 与 FastFlags</text>
  <text x="24" y="335" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">社区清单与 GameBanana 预览</text>
  <text x="24" y="356" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">免安装换字体，停用即还原</text>

  <rect x="24" y="370" width="72" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="60" y="386" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="11.5" font-weight="600">ZIP 校验</text>
  <rect x="104" y="370" width="84" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="146" y="386" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_MONO}" font-size="11.5" font-weight="600">FastFlags</text>

  <!-- Row 2 Middle: Monet Theme & Launch Styles -->
  {asym_rect(285, 214, 270, 194, 16, 16, 16, 16, t['secondary_c'])}
  <rect x="309" y="238" width="42" height="42" rx="14" fill="{t['secondary_badge']}"/>
  {icon_svg("palette", 319, 248, 22, t['on_secondary_c'], 2.0)}

  <text x="309" y="308" fill="{t['on_secondary_c']}" font-family="{FONT_SANS}" font-size="20" font-weight="700">莫奈主题与样式</text>
  <text x="309" y="335" fill="{t['on_secondary_sub']}" font-family="{FONT_SANS}" font-size="13.5">HCT 色阶与深浅高对比联动</text>
  <text x="309" y="356" fill="{t['on_secondary_sub']}" font-family="{FONT_SANS}" font-size="13.5">时段自动配色与多款启动样式</text>

  <!-- Solid Monet Swatch Pills -->
  <rect x="309" y="371" width="49" height="22" rx="11" fill="{sw[0]}"/>
  <rect x="367" y="371" width="49" height="22" rx="11" fill="{sw[1]}"/>
  <rect x="425" y="371" width="49" height="22" rx="11" fill="{sw[2]}"/>
  <rect x="483" y="371" width="49" height="22" rx="11" fill="{sw[3]}"/>

  <!-- Row 2 Right: Streaming & Integrations -->
  {asym_rect(569, 214, 271, 194, 16, 16, 28, 16, t['surface'])}
  <rect x="593" y="238" width="42" height="42" rx="14" fill="{t['surface_highest']}"/>
  {icon_svg("radio", 603, 248, 22, t['primary'], 2.0)}

  <text x="593" y="308" fill="{t['on_bg']}" font-family="{FONT_SANS}" font-size="20" font-weight="700">直播与桌面集成</text>
  <text x="593" y="335" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">RB-Linker B 站弹幕加好友</text>
  <text x="593" y="356" fill="{t['on_var']}" font-family="{FONT_SANS}" font-size="13.5">Discord RPC、活动追踪与清理</text>

  <rect x="593" y="370" width="84" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="635" y="386" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_MONO}" font-size="11.5" font-weight="600">RB-Linker</text>
  <rect x="685" y="370" width="96" height="24" rx="12" fill="{t['surface_high']}"/>
  <text x="733" y="386" text-anchor="middle" fill="{t['on_var']}" font-family="{FONT_MONO}" font-size="11.5" font-weight="600">Discord RPC</text>
</svg>'''


def keycap(x, y, w, label, t):
    return (
        f'<rect x="{x}" y="{y + 3}" width="{w}" height="24" rx="7" fill="{t["key_base"]}"/>'
        f'<rect x="{x}" y="{y}" width="{w}" height="24" rx="7" fill="{t["key_face"]}"/>'
        f'<text x="{x + w / 2:.1f}" y="{y + 16}" text-anchor="middle" fill="{t["on_bg"]}" '
        f'font-family="{FONT_MONO}" font-size="11.5" font-weight="700">{esc(label)}</text>'
    )


def render_shortcuts(t):
    cards = [
        (["Alt", "F"], "游戏内叠加层"),
        (["Alt", "Shift", "S"], "30 秒即时回放"),
        (["Alt", "J"], "弹幕回复面板"),
        (["Esc"], "收起面板"),
    ]
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="840" height="154" viewBox="0 0 840 154" fill="none">',
        f'<rect x="0" y="0" width="840" height="154" rx="26" fill="{t["surface"]}"/>',
        f'<rect x="22" y="18" width="32" height="32" rx="11" fill="{t["primary_c"]}"/>',
        icon_svg("keyboard", 29, 25, 18, t["on_primary_c"], 2.0),
        f'<text x="64" y="40" fill="{t["on_bg"]}" font-family="{FONT_SANS}" font-size="16" font-weight="700">常用快捷键</text>',
    ]

    key_widths = {"Alt": 38, "Shift": 50, "F": 28, "S": 28, "J": 28, "Esc": 42}
    for idx, (keys, label) in enumerate(cards):
        cx = 22 + idx * (191 + 11)
        cy = 62
        cw = 191
        parts.append(f'<rect x="{cx}" y="{cy}" width="{cw}" height="72" rx="16" fill="{t["surface_high"]}"/>')

        total_w = sum(key_widths[k] for k in keys) + (len(keys) - 1) * 14
        kx = cx + (cw - total_w) / 2.0
        ky = cy + 12
        for ki, k in enumerate(keys):
            kw = key_widths[k]
            parts.append(keycap(kx, ky, kw, k, t))
            if ki < len(keys) - 1:
                parts.append(
                    f'<text x="{kx + kw + 7:.1f}" y="{ky + 16}" text-anchor="middle" '
                    f'fill="{t["muted"]}" font-family="{FONT_MONO}" font-size="11" font-weight="700">+</text>'
                )
            kx += kw + 14

        parts.append(
            f'<text x="{cx + cw / 2:.1f}" y="{cy + 58}" text-anchor="middle" '
            f'fill="{t["on_var"]}" font-family="{FONT_SANS}" font-size="12.5" font-weight="600">{esc(label)}</text>'
        )

    parts.append("</svg>")
    return "\n".join(parts)


def render_release(t, data):
    version = esc(data["version"])
    stars = esc(data["stars"])
    forks = esc(data["forks"])
    active_channel = data.get("channel", "Alpha")

    channels = ["Daily", "Alpha", "Stable"]
    seg_w = 64
    seg_gap = 3
    start_x = 240
    ch_parts = []
    for i, ch in enumerate(channels):
        sx = start_x + i * (seg_w + seg_gap)
        tl = 16 if i == 0 else 5
        bl = 16 if i == 0 else 5
        tr = 16 if i == 2 else 5
        br = 16 if i == 2 else 5
        is_active = ch == active_channel
        bg = t["primary"] if is_active else t["primary_c_deep"]
        fg = t["on_primary"] if is_active else t["on_primary_c"]
        ch_parts.append(asym_rect(sx, 48, seg_w, 34, tl, tr, br, bl, bg))
        ch_parts.append(
            f'<text x="{sx + seg_w / 2:.1f}" y="69.5" text-anchor="middle" fill="{fg}" '
            f'font-family="{FONT_SANS}" font-size="12.5" font-weight="700">{ch}</text>'
        )

    ver_font = 18.5 if len(data["version"]) <= 13 else 15.5

    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="840" height="104" viewBox="0 0 840 104" fill="none">
  <!-- Left Release & Update Channels Block -->
  {asym_rect(0, 0, 462, 104, 26, 16, 16, 26, t['primary_c'])}
  <rect x="22" y="34" width="36" height="36" rx="12" fill="{t['primary_c_deep']}"/>
  {icon_svg("tag", 31, 43, 18, t['on_primary_c'], 2.0)}
  <text x="70" y="45" fill="{t['on_primary_sub']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">最新版本</text>
  <text x="70" y="70" fill="{t['on_primary_c']}" font-family="{FONT_MONO}" font-size="{ver_font}" font-weight="700">{version}</text>

  <text x="242" y="37" fill="{t['on_primary_sub']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">更新频道</text>
  {"".join(ch_parts)}

  <!-- Right Live Repo Metrics Block -->
  {asym_rect(476, 0, 364, 104, 16, 26, 26, 16, t['surface'])}

  <!-- Stat 1: Stars -->
  <rect x="492" y="15" width="106" height="74" rx="16" fill="{t['surface_high']}"/>
  {icon_svg("star", 506, 27, 15, t['primary'], 2.0)}
  <text x="528" y="39" fill="{t['muted']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">Star</text>
  <text x="506" y="73" fill="{t['on_bg']}" font-family="{FONT_MONO}" font-size="23" font-weight="700">{stars}</text>

  <!-- Stat 2: Forks -->
  <rect x="605" y="15" width="106" height="74" rx="16" fill="{t['surface_high']}"/>
  {icon_svg("fork", 619, 27, 15, t['tertiary'], 2.0)}
  <text x="641" y="39" fill="{t['muted']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">Fork</text>
  <text x="619" y="73" fill="{t['on_bg']}" font-family="{FONT_MONO}" font-size="23" font-weight="700">{forks}</text>

  <!-- Stat 3: Installer -->
  <rect x="718" y="15" width="106" height="74" rx="16" fill="{t['secondary_c']}"/>
  {icon_svg("pkg", 732, 27, 15, t['on_secondary_c'], 2.0)}
  <text x="754" y="39" fill="{t['on_secondary_sub']}" font-family="{FONT_SANS}" font-size="12" font-weight="600">安装包</text>
  <text x="732" y="72" fill="{t['on_secondary_c']}" font-family="{FONT_MONO}" font-size="20" font-weight="700">NSIS</text>
</svg>'''


def main():
    parser = argparse.ArgumentParser(description="Generate Flowstrap Windows README SVG cards")
    parser.add_argument(
        "--repo",
        default=os.environ.get("GITHUB_REPOSITORY", "Flowstrap/Flowstrap"),
        help="Target GitHub repository in owner/name format",
    )
    parser.add_argument(
        "--offline",
        action="store_true",
        help="Skip GitHub API requests and use local package.json metadata",
    )
    args = parser.parse_args()

    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN") or ""
    data = fetch_repo_data(args.repo, token, args.offline)

    os.makedirs(ASSETS_DIR, exist_ok=True)
    for mode, theme in THEMES.items():
        outputs = {
            f"hero-{mode}.svg": render_hero(theme, mode, data),
            f"bento-{mode}.svg": render_bento(theme),
            f"shortcuts-{mode}.svg": render_shortcuts(theme),
            f"release-{mode}.svg": render_release(theme, data),
        }
        for filename, content in outputs.items():
            with open(os.path.join(ASSETS_DIR, filename), "w", encoding="utf-8", newline="\n") as f:
                f.write(content + "\n")

    print(
        f"Generated README SVG cards in {ASSETS_DIR} "
        f"(repo={args.repo}, version={data['version']}, channel={data['channel']}, "
        f"stars={data['stars']}, forks={data['forks']})"
    )


if __name__ == "__main__":
    main()
