// End-to-end visual and behavioral checks for the Mods catalog, thumbnails, and preview gallery.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { preview } from 'vite';

const screenshotDir = process.env.FLOWSTRAP_SCREENSHOT_DIR || '';

// Build valid small PNG/BMP-free data URLs using an offscreen canvas inside the browser
async function makeSampleImages(page) {
  return page.evaluate(() => {
    const draw = (w, h, fn) => {
      const c = document.createElement('canvas');
      c.width = w;
      c.height = h;
      const ctx = c.getContext('2d');
      fn(ctx, w, h);
      return c.toDataURL('image/png');
    };
    const sky1 = draw(530, 298, (ctx, w, h) => {
      ctx.fillStyle = '#0D4F6C';
      ctx.fillRect(0, 0, w, h);
      ctx.fillStyle = '#00AEC9';
      ctx.fillRect(0, 180, w, h - 180);
      ctx.fillStyle = '#B8F2FF';
      ctx.beginPath();
      ctx.arc(390, 96, 48, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(60, 210, 140, 24);
      ctx.fillRect(60, 244, 96, 14);
    });
    const sky2 = draw(530, 298, (ctx, w, h) => {
      ctx.fillStyle = '#1E2A4A';
      ctx.fillRect(0, 0, w, h);
      ctx.fillStyle = '#4B6CB7';
      ctx.fillRect(0, 175, w, h - 175);
      ctx.fillStyle = '#FDE68A';
      ctx.beginPath();
      ctx.arc(140, 92, 42, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#E2E8F0';
      ctx.fillRect(280, 198, 180, 20);
    });
    const sky3 = draw(530, 298, (ctx, w, h) => {
      ctx.fillStyle = '#3B1F2B';
      ctx.fillRect(0, 0, w, h);
      ctx.fillStyle = '#9D4B5E';
      ctx.fillRect(0, 190, w, h - 190);
      ctx.fillStyle = '#FFD6E0';
      ctx.beginPath();
      ctx.arc(265, 110, 52, 0, Math.PI * 2);
      ctx.fill();
    });
    const cursor1 = draw(32, 32, (ctx) => {
      ctx.clearRect(0, 0, 32, 32);
      ctx.fillStyle = '#111111';
      ctx.beginPath();
      ctx.moveTo(4, 3);
      ctx.lineTo(22, 16);
      ctx.lineTo(13, 18);
      ctx.lineTo(17, 27);
      ctx.lineTo(13, 29);
      ctx.lineTo(9, 20);
      ctx.lineTo(4, 24);
      ctx.closePath();
      ctx.fill();
      ctx.fillStyle = '#FFFFFF';
      ctx.beginPath();
      ctx.moveTo(6, 7);
      ctx.lineTo(18, 15.5);
      ctx.lineTo(11, 17);
      ctx.lineTo(14.5, 25);
      ctx.lineTo(13, 26);
      ctx.lineTo(9.5, 18);
      ctx.lineTo(6, 20.5);
      ctx.closePath();
      ctx.fill();
    });
    const cursor2 = draw(32, 32, (ctx) => {
      ctx.clearRect(0, 0, 32, 32);
      ctx.fillStyle = '#00AEC9';
      ctx.fillRect(8, 8, 16, 16);
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(11, 11, 10, 10);
    });
    return { sky1, sky2, sky3, cursor1, cursor2 };
  });
}

const server = await preview({ preview: { host: '127.0.0.1', port: 0, open: false } });
const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
const errors = [];
let browser;

try {
  browser = await chromium.launch({ channel: process.env.FLOWSTRAP_TEST_BROWSER || 'msedge' });
  const page = await browser.newPage({ locale: 'zh-CN', viewport: { width: 1280, height: 820 }, reducedMotion: 'reduce' });
  page.setDefaultTimeout(10000);
  page.on('pageerror', error => {
    errors.push(error.message);
    console.error('PAGEERROR:', error.message);
  });

  // First load blank page to synthesize valid PNG data URLs
  await page.goto('about:blank');
  const imgs = await makeSampleImages(page);

  await page.addInitScript(({ imgs }) => {
    window.__thumbCalls = [];
    window.__detailCalls = [];
    window.__failThumbOnce = true;

    const gbItems = [
      {
        source: 'gamebanana/roblox',
        id: 'gb-760164',
        name: 'Aurora Horizon Skyboxes',
        description: '来自 GameBanana（天空盒）· 点击查看预览与详情',
        author: 'Rayd0n0',
        category: '天空盒',
        version: 'gb-1797779999',
        size: null,
        update: false,
        likes: 42,
        views: 1280,
        thumbnail: { id: 'thumb', caption: '极光地平线', width: 530, height: 298 },
        previews: [
          { id: 'img-0', caption: '极光地平线', width: 530, height: 298 },
          { id: 'img-1', caption: '午夜星河', width: 530, height: 298 }
        ],
        payload: { host: 'gamebanana.com', modId: 760164, profileUrl: 'https://gamebanana.com/mods/760164' }
      },
      {
        source: 'gamebanana/roblox',
        id: 'gb-759476',
        name: 'Minimal Clean Texture Pack',
        description: '来自 GameBanana（材质）· 点击查看预览与详情',
        author: 'Zion',
        category: '材质',
        version: 'gb-1797668193',
        size: null,
        update: false,
        likes: 19,
        views: 346,
        thumbnail: { id: 'thumb', caption: '简洁材质', width: 530, height: 298 },
        previews: [
          { id: 'img-0', caption: '简洁材质', width: 530, height: 298 }
        ],
        payload: { host: 'gamebanana.com', modId: 759476, profileUrl: 'https://gamebanana.com/mods/759476' }
      },
      {
        source: 'gamebanana/roblox',
        id: 'gb-750001',
        name: 'No Preview Audio Pack',
        description: '来自 GameBanana（音效）· 点击查看预览与详情',
        author: 'AudioMaker',
        category: '音效',
        version: 'gb-1797600000',
        size: 1048576,
        update: false,
        likes: 7,
        views: 120,
        previews: [],
        payload: { host: 'gamebanana.com', modId: 750001, profileUrl: 'https://gamebanana.com/mods/750001' }
      }
    ];

    const corestrapItems = [
      {
        source: 'selvoxel/corestrap',
        id: 'cursor-2006',
        name: '经典光标 · 2006',
        description: '替换默认箭头和远距离指针。建议只启用一套光标。',
        author: 'selvoxel',
        category: '光标',
        version: 'abcdef0123456789abcdef0123456789abcdef01',
        size: 4096,
        update: false,
        thumbnail: { id: 'thumb', caption: '默认指针' },
        previews: [
          { id: 'img-0', caption: '默认指针' },
          { id: 'img-1', caption: '悬停指针' }
        ],
        payload: { paths: ['content/textures/Cursors/KeyboardMouse/ArrowCursor.png', 'content/textures/Cursors/KeyboardMouse/ArrowFarCursor.png'] }
      },
      {
        source: 'selvoxel/corestrap',
        id: 'sounds-classic',
        name: '经典角色音效',
        description: '将脚步、跳跃和起身动作换回旧版音效。',
        author: 'selvoxel',
        category: '音效',
        version: '1234567890abcdef1234567890abcdef12345678',
        size: 98304,
        update: false,
        previews: [],
        payload: { paths: ['content/sounds/action_jump.mp3'] }
      }
    ];

    const skyItems = [
      {
        source: 'purplesstrat/skyboxes',
        id: 'NightSky',
        name: 'NightSky',
        description: '替换默认天空的六面贴图。',
        author: 'purplesstrat',
        category: '天空盒',
        version: 'fedcba9876543210fedcba9876543210fedcba98',
        size: 524288,
        update: false,
        previews: [],
        payload: { paths: ['content/sky/sky512_bk.tex'] }
      }
    ];

    const thumbMap = {
      'gamebanana/roblox:gb-760164:thumb': imgs.sky1,
      'gamebanana/roblox:gb-760164:img-0': imgs.sky1,
      'gamebanana/roblox:gb-760164:img-1': imgs.sky2,
      'gamebanana/roblox:gb-759476:thumb': imgs.sky3,
      'gamebanana/roblox:gb-759476:img-0': imgs.sky3,
      'selvoxel/corestrap:cursor-2006:thumb': imgs.cursor1,
      'selvoxel/corestrap:cursor-2006:img-0': imgs.cursor1,
      'selvoxel/corestrap:cursor-2006:img-1': imgs.cursor2
    };

    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') return 1;
        if (cmd === 'plugin:window|is_maximized') return false;
        if (cmd === 'load_backend_state') return { config: { themeMode: 'dark', seedColor: '#00AEC9', modCatalog: { sources: [], autoCheck: true } }, mods: [] };
        if (cmd === 'rb_linker_get_config') return { config: {} };
        if (cmd === 'rb_linker_status') return { running: false };
        if (cmd === 'roblox_storage') return { path: 'D:/Roblox', bytes: 1024 };
        if (cmd === 'configure_overlay') return;
        if (cmd === 'check_app_update') return { managed: true, staged: false, release: { channel: 'alpha', published: false, currentVersion: '0.1.7-alpha', latestVersion: '0.1.7-alpha', updateAvailable: false } };
        if (cmd === 'fetch_mod_catalog') {
          if (args.source === 'gamebanana/roblox') return gbItems;
          if (args.source === 'selvoxel/corestrap') return corestrapItems;
          if (args.source === 'purplesstrat/skyboxes') return skyItems;
          return [];
        }
        if (cmd === 'fetch_mod_thumbnail') {
          const k = `${args.source}:${args.id}:${args.previewId}`;
          window.__thumbCalls.push(k);
          if (k === 'gamebanana/roblox:gb-760164:img-1' && window.__failThumbOnce) {
            window.__failThumbOnce = false;
            throw new Error('模拟临时网络错误');
          }
          const url = thumbMap[k];
          if (!url) throw new Error('missing');
          return url;
        }
        if (cmd === 'fetch_mod_details') {
          window.__detailCalls.push(`${args.source}:${args.id}`);
          if (args.id === 'gb-760164') {
            return {
              description: '包含多组高清极光与星河天空盒。\n解压后自动覆盖 content/sky/。',
              size: 19279262,
              fileName: 'aurora_sky.zip',
              downloadCount: 73,
              previews: [
                { id: 'img-0', caption: '极光地平线', width: 530, height: 298 },
                { id: 'img-1', caption: '午夜星河', width: 530, height: 298 },
                { id: 'img-2', caption: '绯红暮色', width: 530, height: 298 }
              ]
            };
          }
          return { description: null, size: null, fileName: null, downloadCount: null, previews: [] };
        }
        return null;
      }
    };
  }, { imgs });

  // Inject img-2 into mock thumbMap on page load once needed
  await page.goto(origin);
  await page.waitForFunction(() => Boolean(window.FlowstrapAPI));
  await page.evaluate((sky3) => {
    const orig = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === 'fetch_mod_thumbnail' && args.id === 'gb-760164' && args.previewId === 'img-2') {
        window.__thumbCalls.push('gamebanana/roblox:gb-760164:img-2');
        return sky3;
      }
      return orig(cmd, args);
    };
  }, imgs.sky3);

  await page.locator('#desktopNav [data-page="mods"]').click();
  await page.waitForSelector('#catalogGrid .community-card');

  // 1. GameBanana appears first before Skyboxes
  const firstCardTitle = await page.locator('#catalogGrid .community-card .item-title').first().textContent();
  assert.equal(firstCardTitle?.trim(), 'Aurora Horizon Skyboxes');

  // 2. Thumbnails lazy-load via fetch_mod_thumbnail; cursor gets .is-pixel; no-preview gets .is-emblem
  await page.waitForSelector('.catalog-thumb[data-thumb-id="gb-760164"] img');
  await page.waitForSelector('.catalog-thumb[data-thumb-id="cursor-2006"] img.is-pixel');
  const emblemCount = await page.locator('.catalog-thumb.is-emblem').count();
  assert.ok(emblemCount >= 2, `expected at least 2 emblem cards, got ${emblemCount}`);

  // Badge shows preview count on multi-preview GameBanana card
  const badgeText = await page.locator('.catalog-thumb[data-thumb-id="gb-760164"] .catalog-thumb-badge').textContent();
  assert.match(badgeText || '', /2 张预览/);

  // Screenshot: dark mode cards
  if (screenshotDir) {
    await fs.mkdir(screenshotDir, { recursive: true });
    await page.screenshot({ path: path.join(screenshotDir, 'mods-cards-dark.png') });
  }

  // Re-render check: searching and clearing should NOT re-fetch already cached thumbnails
  const thumbCallsBefore = await page.evaluate(() => window.__thumbCalls.filter(k => k === 'gamebanana/roblox:gb-760164:thumb').length);
  await page.locator('#catalogSearch').fill('Aurora');
  await page.locator('#catalogSearch').dispatchEvent('input');
  await page.waitForSelector('.catalog-thumb[data-thumb-id="gb-760164"] img');
  const thumbCallsAfter = await page.evaluate(() => window.__thumbCalls.filter(k => k === 'gamebanana/roblox:gb-760164:thumb').length);
  assert.equal(thumbCallsBefore, 1);
  assert.equal(thumbCallsAfter, 1);
  await page.locator('#catalogSearch').fill('');
  await page.locator('#catalogSearch').dispatchEvent('input');

  // 3. Click thumbnail to open #modDetails, trigger fetch_mod_details
  await page.locator('.catalog-thumb[data-thumb-id="gb-760164"]').click();
  await page.waitForSelector('#modDetails[open]');
  await page.waitForFunction(() => document.getElementById('modDescription')?.textContent?.includes('高清极光'));
  const factsText = await page.locator('#modFacts').textContent();
  assert.match(factsText || '', /aurora_sky\.zip/);
  assert.match(factsText || '', /73/);
  assert.match(factsText || '', /18\.4 MiB/);

  // Counter should now reflect 3 previews from fetch_mod_details
  await page.waitForFunction(() => document.getElementById('modPreviewCounter')?.textContent === '1 / 3');
  await page.waitForSelector('#modPreviewImg:not([hidden])');
  // Ensure the placeholder is actually hidden (display: none) when image is shown
  const placeholderDisplay = await page.locator('#modPreviewPlaceholder').evaluate(el => getComputedStyle(el).display);
  assert.equal(placeholderDisplay, 'none', `expected #modPreviewPlaceholder to be hidden, got display: ${placeholderDisplay}`);

  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'mods-details-dark.png') });
  }

  // 4. Test failure + retry on img-1 (first load failed via mock, so clicking Next shows retry button or fallback)
  await page.locator('#modPreviewNext').click();
  await page.waitForFunction(() => document.getElementById('modPreviewCounter')?.textContent === '2 / 3');
  await page.waitForSelector('#modPreviewRetry:not([hidden])');
  await page.locator('#modPreviewRetry').click();
  await page.waitForSelector('#modPreviewImg:not([hidden])');

  // 5. Keyboard ArrowRight switches to 3 / 3
  await page.locator('#modDetails').press('ArrowRight');
  await page.waitForFunction(() => document.getElementById('modPreviewCounter')?.textContent === '3 / 3');

  // Close dialog and capture light mode cards screenshot
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.getElementById('modDetails')?.open);

  await page.evaluate(() => {
    document.querySelector('m3e-theme')?.setAttribute('scheme', 'light');
    document.documentElement.dataset.theme = 'light';
  });
  await page.waitForTimeout(150);
  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'mods-cards-light.png') });
  }

  // Check narrow viewport (960x680 minimum desktop size)
  await page.setViewportSize({ width: 960, height: 680 });
  await page.waitForTimeout(120);
  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'mods-cards-light-960.png') });
  }

  assert.equal(errors.length, 0, `Unexpected page errors: ${errors.join('; ')}`);
  console.log('mod-catalog e2e checks passed');
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.httpServer.close(resolve));
}
