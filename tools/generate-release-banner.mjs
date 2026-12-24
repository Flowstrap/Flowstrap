#!/usr/bin/env node
// Shared artwork for release notes, Actions downloads and social posts.
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import { dirname, extname, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { chromium } from 'playwright-core';
import { BANNER_RATIOS, CHANNEL_PRESETS, bannerPalette, detectChannelFromVersion, renderBannerSvg } from '../scripts/release-banner.js';

// The 0.4.0 barrel imports extensionless ESM modules that only bundlers
// resolve. Load its HCT entry in Node without starting a Vite server.
const { Hct } = await import(new URL('hct/hct.js', import.meta.resolve('@material/material-color-utilities')));
const { values: args } = parseArgs({ options: {
  ...Object.fromEntries(['from', 'to', 'version', 'mode', 'channel', 'scheme', 'seed', 'ratio', 'out', 'pack'].map(key => [key, { type: 'string' }])),
  wordmark: { type: 'boolean' }, changelog: { type: 'boolean' },
} });
const read = file => readFile(new URL(`../${file}`, import.meta.url), 'utf8');
const mode = args.mode ?? 'update';
const ratio = args.ratio ?? 'release';
const to = args.version ?? args.to ?? JSON.parse(await read('package.json')).version;
const channel = args.channel ?? detectChannelFromVersion(to);
let from = args.from ?? '';
if (args.changelog && args.from == null) {
  // Use only the immediate predecessor in this release's own compare link.
  const match = (await read('CHANGELOG.md')).match(/^## \[([^\]]+)\]\(https:\/\/github\.com\/Flowstrap\/Flowstrap\/compare\/v([\w.+-]+?)\.\.\.v([\w.+-]+)\)/m);
  if (match && match[1] === to && match[3] === to) from = match[2];
}
if (!['update', 'current'].includes(mode) || !Object.hasOwn(CHANNEL_PRESETS, channel) || !Object.hasOwn(BANNER_RATIOS, ratio)) {
  throw new Error('横幅类型、频道或比例无效');
}
if (!to || ![to, from].every(v => /^[a-z0-9.+-]{0,100}$/i.test(v)) || (args.seed && !/^#[a-f0-9]{6}$/i.test(args.seed))) {
  throw new Error('版本号或种子色无效');
}
if ((args.scheme && !['light', 'dark'].includes(args.scheme)) || (args.pack && args.out)) {
  throw new Error('请选择 light 或 dark，且不要同时使用 --pack 和 --out');
}
const { width, height } = BANNER_RATIOS[ratio];
const art = scheme => renderBannerSvg({
  channel, ratio, wordmark: args.wordmark, palette: bannerPalette(Hct, channel, { scheme, color: args.seed }),
  ...(mode === 'current' ? { version: to } : { fromVersion: from, toVersion: to }),
});

// Print the actual SVG, not an <img> whose isolated font context could
// silently substitute a serif font on an English Windows runner.
async function openPrinter() {
  const browser = await chromium.launch({ channel: 'msedge' });
  try {
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
    const font = name => new URL(`../public/fonts/${name}.ttf`, import.meta.url);
    const sources = { '/inter.ttf': font('inter'), '/sc.ttf': font('notosanssc') };
    await page.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin !== 'https://banner.invalid') return route.abort();
      if (Object.hasOwn(sources, url.pathname)) {
        return route.fulfill({ contentType: 'font/ttf', body: await readFile(sources[url.pathname]) });
      }
      if (url.pathname !== '/') return route.abort();
      await route.fulfill({ contentType: 'text/html; charset=utf-8', body: `<!doctype html><html lang="zh-CN"><style>
        @font-face { font-family: Inter; font-weight: 100 900; src: url(/inter.ttf) }
        @font-face { font-family: 'Noto Sans SC'; font-weight: 100 900; src: url(/sc.ttf) }
        body { margin: 0; } svg { display: block; }
      </style><body></body></html>` });
    });
    await page.goto('https://banner.invalid/');
    return { browser, page };
  } catch (error) { await browser.close(); throw error; }
}

let printer;
async function output(filename, svg) {
  const dest = resolve(filename);
  await mkdir(dirname(dest), { recursive: true });
  if (extname(dest) === '.svg') {
    await writeFile(dest, svg + '\n');
  } else if (extname(dest) === '.png') {
    printer ??= await openPrinter();
    await printer.page.evaluate(async markup => {
      document.body.innerHTML = markup;
      const fonts = await Promise.all([document.fonts.load('800 60px Inter'), document.fonts.load('800 60px "Noto Sans SC"')]);
      await document.fonts.ready;
      if (fonts.some(list => !list.length)) throw new Error('横幅字体加载失败');
    }, svg);
    await printer.page.screenshot({ path: dest, scale: 'device' });
  } else throw new Error('输出文件必须为 .svg 或 .png');
  console.log(`Generated ${dest}`);
}

try {
  if (args.pack) {
    for (const scheme of ['light', 'dark']) {
      const base = resolve(args.pack, `flowstrap-${mode}-${scheme}`);
      const svg = art(scheme);
      await output(base + '.svg', svg);
      await output(base + '.png', svg);
    }
  } else if (args.out) await output(args.out, art(args.scheme ?? 'dark'));
  else process.stdout.write(art(args.scheme ?? 'dark') + '\n');
} finally { await printer?.browser.close(); }
