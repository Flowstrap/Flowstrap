/**
 * Flowstrap Release Banner Renderer (Material 3 Expressive)
 * Adapted from the Flowstrap release banners kit. The launcher and the
 * publishing tool share the same lettering, emblem, stamps and geometry.
 */

export const BANNER_RATIOS = {
  release: { width: 1280, height: 560 },
  '16x9':  { width: 1280, height: 720 },
  og:      { width: 1200, height: 630 },
};

export const CHANNEL_PRESETS = {
  daily: {
    seed: '#4a5096', seal: [12, 1, 0.87, 15],
    title: '每日构建更新',
    ticker: '每日构建更新  DAILY BUILD',
    categoryTitle: '每日构建版',
    currentTicker: '当前版本  CURRENT VERSION  ·  DAILY BUILD',
  },
  alpha: {
    seed: '#b36617', seal: [4, 1.04, 0.72, 45],
    title: '测试版更新',
    ticker: '测试版更新  ALPHA UPDATE',
    categoryTitle: '公开测试版',
    currentTicker: '当前版本  CURRENT VERSION  ·  ALPHA CHANNEL',
  },
  stable: {
    seed: '#00aec9', seal: [8, 1, 0.85, 22.5],
    title: '正式版更新',
    ticker: '正式版更新  RELEASE UPDATE',
    categoryTitle: '正式稳定版',
    currentTicker: '当前版本  CURRENT VERSION  ·  STABLE RELEASE',
  },
};

// HCT gives both the desktop view and the exported art the same tonal steps.
// When a launcher theme seed is supplied, keep the entire banner inside the
// launcher's Monet hue family (low-chroma tonal surface + rich primary seal)
// so it blends natively into the shell; standalone exports without a seed
// keep each channel's signature preset colour.
export function bannerPalette(Hct, channel, { color, scheme, variant, contrast } = {}) {
  const hct = hex => Hct.fromInt(parseInt('ff' + hex.slice(1), 16));
  const toHex = (h, c, t) => '#' + Hct.from(h, c, t).toInt().toString(16).slice(-6);
  const base = hct(CHANNEL_PRESETS[channel].seed);
  const hasTheme = /^#[a-f\d]{6}$/i.test(color);
  const theme = hasTheme ? hct(color) : base;
  const intensity = variant === 'monochrome' ? 0 : variant === 'vibrant' ? 1.22 : variant === 'tonal-spot' ? .8 : 1;
  const extra = contrast === 'high' ? 10 : contrast === 'medium' ? 5 : 0;
  const light = scheme === 'light';

  const hue = hasTheme ? theme.hue : base.hue;
  const surfaceChroma = hasTheme
    ? Math.min(26, theme.chroma * 0.52) * intensity
    : base.chroma * intensity;
  const accentChroma = hasTheme
    ? Math.min(54, Math.max(theme.chroma * 1.05, Math.min(theme.chroma, 18))) * intensity
    : base.chroma * intensity;

  const surface = n => toHex(hue, surfaceChroma, n);
  const accent = n => toHex(hue, accentChroma, n);
  const mid = light ? (hasTheme ? 89 : 86) : (hasTheme ? 19 : channel === 'daily' ? 30 : 37);

  return {
    base: surface(mid),
    tileBright: surface(mid + (light ? 5 : 5)),
    tileMid: surface(mid + (light ? 2 : 3)),
    tileDeep: surface(mid - (light ? 4 : 3)),
    tileDarker: surface(mid - (light ? 7 : 5)),
    leftCard: surface(light ? 96 + extra / 3 : hasTheme ? mid + 6 - extra * 0.6 : mid + 5 - extra),
    text: surface(light ? 12 - extra : 99),
    arrow: accent(light ? 34 - extra : hasTheme ? 82 + extra * 0.8 : 94),
    ribbonBg: surface(light ? 81 + extra * 0.4 : mid - 7 - extra * 0.5),
    ribbonText: surface(light ? 22 - extra : 82 + extra),
    sealOuter: accent(light ? 75 : hasTheme ? 30 : mid - 15),
    sealInner: accent(light ? 87 : hasTheme ? 20 : mid - 7),
    logoRibbonA: accent(light ? 34 - extra : 80 + extra),
    logoRibbonB: accent(light ? 20 - extra : 93),
  };
}

const SVG_FONT =
  "'Inter', 'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei UI', 'Microsoft YaHei', 'Segoe UI', sans-serif";

const FLOW_BAND_PATH =
  'M -140 -11 L -140 -88 A 52 52 0 0 1 -88 -140 L 88 -140 A 52 52 0 0 1 140 -88 L 140 -35 ' +
  'Q 140 -23 128 -23 C 98 -23 88 1 58 1 Q 46 1 46 -11 L 46 -30 A 16 16 0 0 0 30 -46 ' +
  'L -30 -46 A 16 16 0 0 0 -46 -30 Q -46 -23 -58 -23 C -88 -23 -98 1 -128 1 Q -140 1 -140 -11 Z';

function escapeXml(value) {
  return String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function scallopedPath(cx, cy, lobes, rOuter, rInner, rotDeg) {
  const steps = lobes * 24;
  const rot = (rotDeg * Math.PI) / 180;
  const pts = [];
  for (let i = 0; i < steps; i++) {
    const a = (i / steps) * Math.PI * 2;
    const r = (rOuter + rInner) / 2 + ((rOuter - rInner) / 2) * Math.cos(lobes * a);
    const x = cx + Math.cos(a + rot) * r;
    const y = cy + Math.sin(a + rot) * r;
    pts.push(`${i === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(1)}`);
  }
  return `${pts.join(' ')} Z`;
}

function buildM3eTonalPattern(width, height, palette, channel) {
  const tiles = [];
  const cell = 148;
  const tones = [
    palette.tileBright,
    palette.tileMid,
    palette.base,
    palette.tileDeep,
    palette.tileDarker,
  ];
  const seed = channel === 'daily' ? 1 : channel === 'alpha' ? 2 : 3;
  const cols = Math.ceil(width / cell) + 1;
  const rows = Math.ceil(height / cell);

  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const progress = c / Math.max(1, cols - 1);
      const hash = (r * 7 + c * 13 + seed) % 5;
      const idx = Math.min(
        tones.length - 1,
        Math.max(0, Math.round(progress * 3.2) + (hash === 0 ? -1 : hash === 4 ? 1 : 0))
      );
      const x = c * cell + (r % 2 === 0 ? 0 : -cell * 0.45);
      const y = r * cell;
      const size = cell - 10;
      const rx = (r + c + seed) % 3 === 0 ? Math.round(size / 2) : 34;
      tiles.push(
        `<rect x="${Math.round(x)}" y="${Math.round(y)}" width="${size}" height="${size}" rx="${rx}" fill="${tones[idx]}"/>`
      );
    }
  }
  return tiles.join('');
}

const dailyStamp = /\+(?:[\w-]+\.)*daily\.([1-9]\d*)\.([1-9]\d*)\.(\d{4}-\d{2}-\d{2})$/i;

export function detectChannelFromVersion(version) {
  // The actual CI stamp follows the base prerelease, e.g. -alpha+daily.62.1.2026-12-21.
  if (dailyStamp.test(version) || /-(?:daily|nightly)(?:\.|$)/i.test(version)) return 'daily';
  return version.split('+')[0].includes('-') ? 'alpha' : 'stable';
}

function displayVersion(version, shortDate) {
  const build = version.match(dailyStamp);
  if (build) {
    const [, run, attempt, date] = build;
    const day = (shortDate ? date.slice(5) : date).replaceAll('-', '.');
    return `${day} #${run}${attempt === '1' ? '' : '.' + attempt}`;
  }
  const label = version.replace(/^[vV]/, '');
  // Keep the full identifier in the accessible title and selectable launcher text.
  return label.length > 23 ? label.slice(0, 13) + '…' + label.slice(-7) : label;
}

// Fit both labels and the arrow as a unit. Daily build numbers, including a
// retry on the same day, must not be reduced to indistinguishable dates.
function versionLine({ current, from, to, palette, x, y, available }) {
  const fromBuild = from.match(dailyStamp);
  const toBuild = to.match(dailyStamp);
  const sameYear = fromBuild && toBuild && fromBuild[3].slice(0, 4) === toBuild[3].slice(0, 4);
  const first = current ? '当前版本' : displayVersion(from, sameYear);
  const last = displayVersion(to, sameYear);
  const value = current && !toBuild ? `v${last}` : last;
  const units = str => [...str].reduce((n, c) => n + (/[. :]/.test(c) ? .29 : /[il]/.test(c) ? .31 : .645), 0);
  const gap = current ? 156 : first ? 56 : 0;
  const scale = Math.min(50, (available - gap) / (units(value) + (current ? 0 : units(first))));
  const firstWidth = current ? 0 : units(first) * scale;
  const endX = x + firstWidth + gap;
  const text = (pos, str) => `<text x="${pos}" y="${y}" fill="${palette.text}" font-size="${scale}" font-weight="800" letter-spacing="-0.02em">${escapeXml(str)}</text>`;
  let prefix = '';
  if (current) {
    prefix = `<text x="${x}" y="${y-2}" fill="${palette.arrow}" font-size="30" font-weight="700">当前版本</text>
      <rect x="${x+136}" y="${y-27}" width="3" height="26" rx="1.5" fill="${palette.arrow}"/>`;
  } else if (first) {
    prefix = `${text(x, first)}<path transform="translate(${endX-36} ${y-scale*.36})" d="M0 -10 L16 0 L0 10 Z" fill="${palette.arrow}"/>`;
  }
  return { svg: prefix + text(endX, value), width: firstWidth + gap + units(value) * scale };
}

export function renderBannerSvg({ channel, version, fromVersion = '', toVersion, palette, ratio = 'release', wordmark = false }) {
  const current = Boolean(version);
  const to = version || toVersion;
  if (!to || !Object.hasOwn(CHANNEL_PRESETS, channel) || !Object.hasOwn(BANNER_RATIOS, ratio)) {
    throw new Error('缺少版本号或横幅类型无效');
  }
  const preset = CHANNEL_PRESETS[channel];
  const title = current ? preset.categoryTitle : preset.title;
  const label = current ? `当前版本 ${to}` : fromVersion ? `${fromVersion} → ${to}` : to;
  const alt = escapeXml(`Flowstrap ${title}，${label}`);
  const ticker = ((current ? preset.currentTicker : preset.ticker) + '    ').repeat(7);
  const { width: w, height: h } = BANNER_RATIOS[ratio];
  const midY = h / 2, ribbonH = ratio === 'release' ? 48 : 54;
  const plateH = ratio === 'release' ? 204 : 232;
  const sealCx = Math.round(w * .745);
  const sealR = Math.round(Math.min((h - 2*ribbonH) * .405, 198));
  const [lobes, outer, inner, rotation] = preset.seal;
  const seal = scallopedPath(sealCx, midY, lobes, sealR * outer, sealR * inner, rotation);
  const markY = wordmark ? midY - Math.round(sealR * .14) : midY;
  const markScale = (sealR * (wordmark ? .96 : 1.18)) / 360;
  const left = 96;
  const line = versionLine({ current, from: fromVersion, to, palette, x: left, y: midY+58, available: w*.57 - left - 65 });
  const plateW = Math.max(540, Math.ceil(left + line.width + 65));
  const ribbon = (x, y, cls) => `<rect y="${y}" width="${w}" height="${ribbonH}" fill="${palette.ribbonBg}"/>
    <text class="fs-banner-ribbon ${cls}" x="${x}" y="${y+Math.round(ribbonH*.67)}" fill="${palette.ribbonText}" font-size="22" font-weight="700" letter-spacing="0.06em" xml:space="preserve">${ticker}</text>`;

  // Standalone paths instead of document-global defs: multiple banners may
  // coexist, and the same SVG can be opened in an external editor.
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img" aria-label="${alt}" data-channel="${channel}" data-mode="${current ? 'current' : 'update'}" font-family="${SVG_FONT}" style="font-variant-numeric:tabular-nums;overflow:hidden">
  <title>${alt}</title>
  <g aria-hidden="true">
    <rect width="${w}" height="${h}" fill="${palette.base}"/>
    ${buildM3eTonalPattern(w, h, palette, channel)}
    <rect class="fs-banner-plate" x="${-plateH/2}" y="${midY-plateH/2}" width="${plateW+plateH/2}" height="${plateH}" rx="${plateH/2}" fill="${palette.leftCard}"/>
    <text x="${left}" y="${midY-14}" fill="${palette.text}" font-size="60" font-weight="800" letter-spacing="0.01em">${title}</text>
    ${line.svg}
    <path class="fs-banner-seal" d="${seal}" fill="${palette.sealOuter}"/>
    <g class="fs-banner-mark" transform="translate(${sealCx} ${markY}) scale(${markScale.toFixed(5)}) rotate(15)">
      <g fill="${palette.sealInner}">
        <rect x="-176" y="-176" width="352" height="352" rx="96"/>
        <rect x="-176" y="-176" width="352" height="352" rx="96" transform="rotate(45)"/>
      </g>
      <path d="${FLOW_BAND_PATH}" fill="${palette.logoRibbonA}"/>
      <path d="${FLOW_BAND_PATH}" transform="rotate(180)" fill="${palette.logoRibbonB}"/>
    </g>${wordmark ? `<text x="${sealCx}" y="${midY+Math.round(sealR*.56)}" text-anchor="middle" fill="${palette.text}" font-size="28" font-weight="800">Flowstrap</text>` : ''}
    ${ribbon(-32, 0, 'fs-banner-ribbon-top')}
    ${ribbon(-136, h-ribbonH, 'fs-banner-ribbon-bottom')}
  </g>
</svg>`;
}
