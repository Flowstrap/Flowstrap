// Exercise the packaged pages, never a real account, game or Bilibili endpoint.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { preview } from 'vite';
import { readFile } from 'node:fs/promises';
import { detectChannelFromVersion } from '../scripts/release-banner.js';

const server = await preview({ preview: { host: '127.0.0.1', port: 0, open: false } });
const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
const errors = [];
let browser;
try {
  browser = await chromium.launch({ channel: process.env.FLOWSTRAP_TEST_BROWSER || 'msedge' });
  const page = await browser.newPage({ locale: 'zh-CN', viewport: { width: 1280, height: 820 }, reducedMotion: 'reduce' });
  page.setDefaultTimeout(10000);
  page.on('pageerror', error => { errors.push(error.message); console.error(error.message); });
  await page.goto(origin);
  await page.waitForFunction(() => Boolean(window.FlowstrapAPI));
  await page.locator('#desktopNav [data-page="integrations"]').click();
  const config = () => page.evaluate(() => window.FlowstrapAPI.getConfig());
  assert.equal((await config()).keepInBackground, false);
  await page.locator('#swKeepInBackground').click();
  assert.equal((await config()).keepInBackground, true);
  const flags = async () => {
    const { showcase, thirdPartyOverlay } = (await config()).overlay;
    return [showcase, thirdPartyOverlay];
  };
  assert.deepEqual(await flags(), [false, false]);
  await page.locator('#swShowcase').click();
  assert.deepEqual(await flags(), [true, false]);
  assert.equal(await page.locator('#swMonitorFallback').evaluate(el => el.disabled), true);
  await page.locator('#swThirdPartyOverlay').click();
  await page.locator('#swShowcase').click();
  assert.deepEqual(await flags(), [false, true]);
  await page.locator('#swThirdPartyOverlay').click();
  assert.equal(await page.locator('#swMonitorFallback').evaluate(el => el.disabled), false);
  await page.locator('#chatPosition [aria-label="左上角"]').click();
  await page.locator('#chatPosition [aria-label="左上角"]').press('ArrowRight');
  const prefs = (await config()).overlay;
  assert.deepEqual([prefs.chatX, prefs.chatY, prefs.chatShortcut], [1, 0, 'Alt+J']);
  await page.locator('#chatShortcut').click();
  await page.keyboard.press('Alt+k');
  assert.equal((await config()).overlay.chatShortcut, 'Alt+K');

  await page.locator('#chatOpacityThumb').press('Home');
  assert.equal((await config()).overlay.chatOpacity, 0);
  await page.locator('#chatOpacityThumb').press('End');
  assert.equal((await config()).overlay.chatOpacity, 100);
  // Verify HUD lyrics controls (checkbox, translation & auto-width switches, timing offset).
  assert.equal((await config()).overlay.hudLyrics, true);
  assert.equal((await config()).overlay.hudLyricsTranslation, true);
  assert.equal((await config()).overlay.hudLyricsAutoWidth, true);
  assert.equal((await config()).overlay.hudLyricsOffsetMs, 0);
  await page.locator('#hudLyricsOffsetPlus').click();
  assert.equal((await config()).overlay.hudLyricsOffsetMs, 200);
  assert.equal(await page.locator('#hudLyricsOffsetReset').textContent(), '+0.2s');
  await page.locator('#hudLyricsOffsetMinus').click();
  await page.locator('#hudLyricsOffsetMinus').click();
  assert.equal((await config()).overlay.hudLyricsOffsetMs, -200);
  assert.equal(await page.locator('#hudLyricsOffsetReset').textContent(), '-0.2s');
  await page.locator('#hudLyricsOffsetReset').click();
  assert.equal((await config()).overlay.hudLyricsOffsetMs, 0);
  assert.equal(await page.locator('#hudLyricsOffsetReset').textContent(), '0.0s');
  await page.locator('#hudLyricsTranslation').click();
  assert.equal((await config()).overlay.hudLyricsTranslation, false);
  await page.locator('#hudLyricsAutoWidth').click();
  assert.equal((await config()).overlay.hudLyricsAutoWidth, false);
  await page.locator('#hudLyricsAutoWidth').click();
  assert.equal((await config()).overlay.hudLyricsAutoWidth, true);
  await page.locator('#hudLyrics').click();
  assert.equal((await config()).overlay.hudLyrics, false);
  assert.equal(await page.locator('#hudLyricsTranslation').evaluate(el => el.disabled), true);
  assert.equal(await page.locator('#hudLyricsAutoWidth').evaluate(el => el.disabled), true);
  await page.locator('#hudLyrics').click();
  assert.equal((await config()).overlay.hudLyrics, true);
  assert.equal(await page.locator('#hudLyricsTranslation').evaluate(el => el.disabled), false);
  assert.equal(await page.locator('#hudLyricsAutoWidth').evaluate(el => el.disabled), false);
  // The launcher checks the persisted channel on startup. Simulate an old
  // check finishing after a switch and a staged package being superseded.
  const launcher = await browser.newPage({ locale: 'zh-CN', viewport: { width: 960, height: 680 }, reducedMotion: 'reduce' });
  launcher.setDefaultTimeout(10000);
  launcher.on('pageerror', error => { errors.push(error.message); console.error(error.message); });
  await launcher.addInitScript(() => {
    let channel = 'alpha';
    window.channelWrites = [];
    window.openedLinks = [];
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') {
          if (args.event === 'flowstrap:app-update-progress') window.updateProgress = args.handler;
          return 1;
        }
        if (cmd === 'list_supporters') return window.testNames || [];
        if (cmd === 'open_official_link') { window.openedLinks.push(args.key); return; }
        if (cmd === 'load_backend_state') return { config: { appUpdateChannel: channel } };
        if (cmd === 'plugin:window|is_maximized') return false;
        if (cmd === 'rb_linker_get_config') return { config: {} };
        if (cmd === 'rb_linker_status') return { running: false };
        if (cmd === 'roblox_storage') return { path: 'D:/Roblox', bytes: 1024 };
        if (cmd === 'configure_overlay') { window.overlayColor = args.theme.color; return; }
        if (cmd === 'set_app_update_channel') {
          if (window.failSave) throw new Error('保存失败');
          window.channelWrites.push(args.channel);
          channel = args.channel;
          return;
        }
        if (cmd === 'check_app_update') {
          const latestVersion = channel === 'daily' ? '0.1.6-alpha+daily.64.1.2026-12-21' : '0.1.7-alpha';
          const result = { managed: true, staged: channel !== 'stable', release: {
            channel, published: channel !== 'stable', currentVersion: '0.1.6-alpha',
            latestVersion, updateAvailable: channel !== 'stable'
          }};
          if (channel === 'daily') {
            window.updateProgress({ payload: { requestId: args.requestId, version: latestVersion, percent: 0 } });
            return new Promise(resolve => { window.finishDownload = () => resolve(result); });
          }
          if (channel !== 'alpha') return result;
          return new Promise(resolve => { window.finishOldCheck = () => {
            window.updateProgress({ payload: { requestId: args.requestId, version: 'old', percent: 66 } });
            resolve(result);
          }; });
        }
        throw new Error(`Unexpected launcher command ${cmd}`);
      }
    };
  });
  await launcher.goto(origin);
  await launcher.waitForFunction(() => Boolean(window.finishOldCheck));
  await launcher.locator('#desktopNav [data-page="about"]').click();
  await launcher.locator('.about-link-anchor[data-official-link="qq_group"]').click();
  assert.deepEqual(await launcher.evaluate(() => window.openedLinks), ['qq_group']);
  await launcher.locator('#openCredits').click();
  await launcher.getByText('目前还没有公开署名。').waitFor();
  await launcher.evaluate(() => { window.testNames = ['小明','<img src=x>']; });
  await launcher.locator('#refreshCredits').click();
  await launcher.locator('#creditsNames li').first().waitFor();
  assert.deepEqual(await launcher.locator('#creditsNames li').allTextContents(), ['小明','<img src=x>']);
  assert.equal(await launcher.locator('#creditsNames img').count(), 0);
  await launcher.locator('#backToAbout').click();
  const channelButton = value => launcher.locator(`#appUpdateChannel m3e-button[value="${value}"]`);
  const banner = launcher.locator('#currentVersionBanner svg');
  const updateBanner = launcher.locator('#currentVersionBanner svg[data-mode="update"]');
  const installed = JSON.parse(await readFile(new URL('../package.json', import.meta.url))).version;
  assert.equal(await banner.getAttribute('data-channel'), detectChannelFromVersion(installed));
  assert.equal(await banner.getAttribute('data-mode'), 'current');
  assert.equal(await launcher.locator('#appVersionPill').textContent(), `v${installed}`);
  assert.equal(await updateBanner.count(), 0);
  assert.equal(await channelButton('alpha').evaluate(el => el.selected), true);
  await channelButton('alpha').press('ArrowRight');
  await launcher.waitForFunction(() => document.querySelector('#appUpdateStatusLine').textContent.includes('暂未发布正式版'));
  await launcher.evaluate(() => window.finishOldCheck());
  assert.equal(await launcher.locator('#installAppUpdateBtn').isVisible(), false);
  assert.match(await launcher.locator('#appUpdateStatusLine').innerText(), /暂未发布正式版/);
  assert.equal(await banner.getAttribute('data-channel'), 'alpha');
  assert.equal(await updateBanner.count(), 0);
  await channelButton('daily').click();
  // The first progress event morphs the unified banner into update mode before the installer is ready.
  await updateBanner.waitFor();
  assert.equal(await launcher.locator('#installAppUpdateBtn').isVisible(), false);
  assert.equal(await updateBanner.getAttribute('data-channel'), 'daily');
  assert.equal(await updateBanner.getAttribute('data-mode'), 'update');
  assert.match(await updateBanner.getAttribute('aria-label'), /0\.1\.6-alpha → 0\.1\.6-alpha\+daily\.64/);
  assert.equal(await launcher.locator('#appUpdateSettings').getAttribute('data-update-state'), 'downloading');
  assert.equal(await launcher.locator('#appUpdateSettings svg').count(), 1);
  assert.equal(await launcher.locator('#appUpdateSettings').evaluate(el => el.scrollWidth <= el.clientWidth), true);
  const fitsBanner = svg => svg.evaluate(async el => {
    await document.fonts.ready;
    const box = el.getBoundingClientRect();
    const plate = el.querySelector('rect[x^="-"][height="204"]').getBBox();
    const text = [...el.querySelectorAll('text')].filter(node => +node.getAttribute('font-size') > 22);
    return box.width > 0 && Math.abs(box.height / box.width - 7 / 16) < .01 && text.every(node => {
      const b = node.getBBox();
      return b.x >= 0 && b.x + b.width < plate.x + plate.width && b.y >= plate.y && b.y + b.height <= plate.y + plate.height;
    });
  });
  assert.ok(await fitsBanner(updateBanner));
  await launcher.evaluate(() => window.finishDownload());
  await launcher.locator('#installAppUpdateBtn').waitFor();
  assert.equal(await launcher.locator('#appUpdateSettings').getAttribute('data-update-state'), 'ready');
  assert.match(await launcher.locator('#appChannelHint').innerText(), /每日构建/);
  const swatches = () => launcher.locator('#appUpdateSettings svg').evaluateAll(svgs =>
    svgs.map(svg => svg.querySelector('rect').getAttribute('fill')));
  const dark = await swatches();
  await launcher.locator('#quickThemeBtn').click();
  const light = await swatches();
  assert.ok(light.length === 1 && light[0] !== dark[0]);
  await launcher.locator('#desktopNav [data-page="appearance"]').click();
  await launcher.locator('#seedSwatches [data-color="#BE123C"]').click();
  const tinted = await swatches();
  assert.ok(tinted.length === 1 && tinted[0] !== light[0]);
  await launcher.locator('#desktopNav [data-page="home"]').click();
  assert.equal(await launcher.locator('#homeUpdateBanner svg').getAttribute('data-channel'), 'daily');
  assert.match(await launcher.locator('#homeUpdateTitle').textContent(), /已就绪/);
  await launcher.locator('#openAppUpdateBtn').click();
  await updateBanner.waitFor();
  await channelButton('stable').click();
  await launcher.locator('#installAppUpdateBtn').waitFor({ state: 'hidden' });
  assert.equal(await updateBanner.count(), 0);
  assert.equal(await banner.getAttribute('data-mode'), 'current');
  assert.equal(await banner.getAttribute('data-channel'), 'alpha');
  assert.equal(await launcher.locator('#homeUpdateBanner svg').count(), 0);
  assert.equal(await launcher.locator('#homeAppUpdate').evaluate(el => el.hidden), true);
  await launcher.evaluate(() => { window.failSave = true; });
  await channelButton('daily').click();
  assert.equal(await channelButton('stable').evaluate(el => el.selected), true);
  assert.deepEqual(await launcher.evaluate(() => window.channelWrites), ['stable', 'daily', 'stable']);
  const saved = await launcher.evaluate(() => window.FlowstrapAPI.getConfig());
  assert.deepEqual([saved.appUpdateChannel, saved.deployment.channel], ['stable', 'LIVE']);
  assert.ok(await launcher.locator('#appUpdateSettings').evaluate(el => el.scrollWidth <= el.clientWidth));

  // Freeze only the palette scenario; keep the update checks on their normal clock.
  await launcher.clock.setFixedTime(new Date(2026, 0, 15, 10, 30));
  await launcher.locator('#desktopNav [data-page="appearance"]').click();
  const manual = saved.theme.color.toUpperCase(); // Swatch selected for the banners above.
  const seedButton = value => launcher.locator(`#seedMode m3e-button[value="${value}"]`);
  const checkSeed = async (mode, stored = manual) => {
    const fixed = mode === 'fixed';
    await launcher.locator(fixed ? '#seedSwatches' : '#timePalette').waitFor();
    assert.equal(await launcher.locator(fixed ? '#timePalette' : '#seedSwatches').isVisible(), false);
    assert.equal(await seedButton(mode).evaluate(el => el.selected), true);
    const theme = await launcher.evaluate(() => window.FlowstrapAPI.getConfig().theme);
    assert.deepEqual([theme.colorMode, theme.color.toUpperCase()], [mode, stored]);
    const seed = (await launcher.locator('#appTheme').getAttribute('color')).toUpperCase();
    assert.match(seed, /^#[0-9A-F]{6}$/);
    if (fixed) assert.equal(seed, stored);
    await launcher.waitForFunction(color => window.overlayColor?.toUpperCase() === color, seed);
    return seed;
  };
  const shuffle = async previous => {
    await launcher.locator('#shuffleTimeColor').click();
    const next = await checkSeed('time');
    assert.notEqual(next, previous);
    return next;
  };
  const pickTimeColor = async () => {
    await seedButton('time').click();
    const first = await checkSeed('time');
    assert.match(await launcher.locator('#timeColorName').innerText(), /\p{Script=Han}/u);
    const next = await shuffle(first);
    // A random match would make restoring the manual color indistinguishable from pinning.
    return next === manual ? shuffle(next) : next;
  };
  const readLogoMark = () => launcher.locator('#appTheme').evaluate(el => el.style.getPropertyValue('--flow-mark'));
  const readBannerMarkup = () => launcher.locator('#currentVersionBanner svg').evaluate(el => el.outerHTML);
  await checkSeed('fixed');
  const fixedLogoMark = await readLogoMark();
  const fixedBannerMarkup = await readBannerMarkup();
  await pickTimeColor();
  const timedLogoMark = await readLogoMark();
  assert.notEqual(timedLogoMark, fixedLogoMark);
  assert.notEqual(await readBannerMarkup(), fixedBannerMarkup);
  await seedButton('fixed').click();
  await checkSeed('fixed');
  assert.equal(await readLogoMark(), fixedLogoMark);
  assert.equal(await readBannerMarkup(), fixedBannerMarkup);
  const pinned = await pickTimeColor();
  const pinnedLogoMark = await readLogoMark();
  await launcher.locator('#pinTimeColor').click();
  await checkSeed('fixed', pinned);
  assert.equal(await readLogoMark(), pinnedLogoMark);
  assert.notEqual(await readBannerMarkup(), fixedBannerMarkup);

  // Verify live bidirectional language switching (zh-CN -> en -> zh-CN -> system)
  const readSelectTrigger = selector => launcher.locator(selector).evaluate(el => (el.shadowRoot?.textContent || '').trim());
  await launcher.locator('#desktopNav [data-page="engine"]').click();
  await launcher.locator('#resolutionModeGroup m3e-button-segment[data-res-mode="window"]').click();
  await launcher.waitForFunction(() => document.getElementById('resolutionValueReadout')?.textContent === '1920×1080' && !document.getElementById('resolutionControls')?.hidden);
  await launcher.locator('#resolutionPresetChips m3e-button-segment[value="2560x1440"]').click();
  await launcher.waitForFunction(() => document.getElementById('resolutionValueReadout')?.textContent === '2560×1440');
  await launcher.locator('#resolutionModeGroup m3e-button-segment[data-res-mode="default"]').click();
  await launcher.waitForFunction(() => document.getElementById('resolutionValueReadout')?.textContent === '跟随系统' && document.getElementById('resolutionControls')?.hidden);
  // Verify Vulkan warning banner & one-click switch back to Automatic
  await launcher.locator('#selRenderer').click();
  await launcher.getByRole('option', { name: 'Vulkan' }).click();
  await launcher.waitForFunction(() => !document.getElementById('vulkanWarning')?.hidden);
  await launcher.locator('#vulkanSwitchAutoBtn').click();
  await launcher.waitForFunction(() => document.getElementById('vulkanWarning')?.hidden && document.getElementById('selRenderer')?.value === 'Automatic');
  await launcher.locator('#desktopNav [data-page="appearance"]').click();
  await launcher.locator('#selLanguage').click();
  await launcher.getByRole('option', { name: 'English' }).click();
  await launcher.waitForFunction(() => document.documentElement.lang === 'en' && document.getElementById('topBarTitle')?.textContent === 'Appearance');
  assert.equal(await launcher.locator('#desktopNav [data-page="home"] .nav-text').textContent(), 'Overview');
  assert.equal(await readSelectTrigger('#selRenderer'), 'Auto');
  await launcher.locator('#selLanguage').click();
  await launcher.getByRole('option', { name: '中文' }).click();
  await launcher.waitForFunction(() => document.documentElement.lang === 'zh-CN' && document.getElementById('topBarTitle')?.textContent === '外观');
  assert.equal(await launcher.locator('#desktopNav [data-page="home"] .nav-text').textContent(), '概览');
  assert.equal(await readSelectTrigger('#selRenderer'), '自动');
  await launcher.locator('#selLanguage').click();
  await launcher.getByRole('option', { name: '跟随系统' }).click();
  await launcher.waitForFunction(() => localStorage.getItem('flowstrap_locale_v1') === 'system');
  await launcher.close();

  // Browser preview has no native installer bridge. Only supply update metadata.
  await page.setViewportSize({ width: 950, height: 620 });
  await page.goto(`${origin}/installer/index.html`);
  await page.waitForFunction(() => Boolean(window.FlowstrapInstallerAPI));
  await page.evaluate(() => window.FlowstrapInstallerAPI.setUpdateInfo({
    currentVersion: '1.0.0', latestVersion: '1.0.1', updateAvailable: true, installer: {}
  }));
  const installerArt = page.locator('#installerUpdateArtwork svg');
  await installerArt.waitFor();
  assert.equal(await installerArt.getAttribute('data-channel'), 'stable');
  assert.ok(await fitsBanner(installerArt));
  const installerColor = () => installerArt.locator('rect').first().getAttribute('fill');
  const before = await installerColor();
  await page.locator('#schemeToggleBtn').click();
  assert.notEqual(await installerColor(), before);
  await page.evaluate(() => window.FlowstrapInstallerAPI.setUpdateInfo({
    currentVersion: '1.0.0', latestVersion: '1.0.1', updateAvailable: true, installer: null
  }));
  assert.equal(await installerArt.isVisible(), true);
  assert.equal(await page.locator('#updateDownloadBtn').isVisible(), false);
  await page.evaluate(() => window.FlowstrapInstallerAPI.setMode('uninstall'));
  assert.equal(await installerArt.isVisible(), false);

  await page.setViewportSize({ width: 384, height: 442 });
  await page.addInitScript(() => {
    window.sent = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') {
          if (args.event === 'flowstrap:chat-update') window.refreshChat = args.handler;
          if (args.event === 'flowstrap:capture') window.captureUpdate = args.handler;
          return 1;
        }
        if (cmd === 'overlay_snapshot') return {
          prefs: { chatEnabled: true, chatShortcut: 'Alt+K', saveShortcut: 'Ctrl+S' },
          chatConnected: true, chatPhase: 'live',
        };
        if (cmd === 'overlay_action') { window.drawerAction = args.action; return; }
        if (cmd === 'chat_signal') { window.signal = args.signal; return; }
        if (cmd === 'chat_snapshot') return window.snapshot;
        if (cmd === 'chat_avatar') {
          if (args.seq !== 1) return null;
          const image = document.createElement('canvas');
          image.width = image.height = 32;
          image.getContext('2d').fillRect(0, 0, 32, 32);
          return image.toDataURL();
        }
        if (cmd === 'chat_send') {
          if (window.rejectSend) throw new Error('发送失败');
          window.sent.push(args);
          if (window.deferSend) await new Promise((resolve, reject) => {
            window.finishSend = () => resolve();
            window.failSend = () => reject(new Error('发送失败'));
          });
          return;
        }
        throw new Error(`Unexpected command ${cmd}`);
      },
    };
  });
  await page.goto(`${origin}/chat.html`);
  await page.waitForFunction(() => window.signal === 'ready');
  assert.equal(await page.locator('#chat').isVisible(), false);
  const update = state => page.evaluate(async state => {
    window.snapshot = state;
    await window.refreshChat();
  }, state);
  const read = {
    epoch: 7, draftId: 'live-1', replying: false, avatars: true, opacity: 85, shortcut: 'Alt+J',
    compactHeight: 276 / 442 * 100, sendIntervalMs: 2000,
    theme: { scheme: 'dark', color: '#00AEC9', variant: 'expressive', contrast: 'standard' },
    lines: Array.from({ length: 5 }, (_, seq) => ({ seq: seq + 1, name: `用户${seq}`, text: '<img src=x>', moderator: !seq })),
  };
  await update(read);
  await page.locator('#chat').waitFor();
  assert.equal(await page.locator('#chat').evaluate(el => el.offsetHeight), 276);
  assert.equal(await page.locator('#list').evaluate(el => el.inert), true);
  assert.equal(await page.locator('.row').count(), 5);
  await page.locator('m3e-avatar img').first().waitFor();
  assert.equal(await page.locator('.copy img').count(), 0);
  assert.equal(await page.locator('m3e-avatar').nth(1).textContent(), '用');
  const alpha = () => page.evaluate(() => [getComputedStyle(document.body).backgroundColor,
    getComputedStyle(document.querySelector('#chat'), '::before').opacity,
    getComputedStyle(document.querySelector('.message')).opacity]);
  assert.deepEqual(await alpha(), ['rgba(0, 0, 0, 0)', '0.85', '1']);
  await update({ ...read, avatars: false, opacity: 0 });
  assert.equal(await page.locator('m3e-avatar').count(), 0);
  assert.deepEqual(await alpha(), ['rgba(0, 0, 0, 0)', '0', '1']);
  assert.equal(await page.locator('#chat').evaluate(el => getComputedStyle(el).pointerEvents), 'none');
  assert.equal(await page.locator('#msg').isEnabled(), false);
  await update({ ...read, replying: true, epoch: 8, opacity: 36, theme: { ...read.theme, scheme: 'light', contrast: 'high' } });
  assert.deepEqual(await alpha(), ['rgba(0, 0, 0, 0)', '0.36', '1']);
  assert.equal(await page.evaluate(() => document.activeElement.id), 'msg');
  await page.locator('button.row').last().click();
  await page.fill('#msg', '收到');
  await page.dispatchEvent('#msg', 'compositionstart');
  await page.locator('#compose').evaluate(form => form.requestSubmit());
  assert.deepEqual(await page.evaluate(() => window.sent), []);
  await page.dispatchEvent('#msg', 'compositionend');
  await page.evaluate(() => {
    window.deferSend = true;
    window.keptRow = document.querySelector('.row:last-child');
    window.keptAvatar = window.keptRow.querySelector('m3e-avatar');
    window.keptField = document.querySelector('#msg');
  });
  await page.keyboard.press('Enter');
  assert.deepEqual(await page.evaluate(() => window.sent), [{ text: '@用户4 收到', epoch: 8 }]);
  assert.equal(await page.locator('#msg').inputValue(), '');
  assert.equal(await page.locator('#mention').isVisible(), false);
  assert.equal(await page.evaluate(() => document.activeElement === window.keptField), true);
  await page.keyboard.insertText('第二条');
  await page.keyboard.press('Enter'); // A pending request cannot be submitted twice.
  await page.evaluate(() => { window.deferSend = false; window.finishSend(); });
  await page.locator('#wait').waitFor();
  await page.keyboard.press('Enter'); // Cooldown only blocks submission, not typing.
  assert.equal(await page.evaluate(() => window.sent.length), 1);
  assert.equal(await page.locator('#msg').inputValue(), '第二条');
  assert.equal(await page.evaluate(() => window.signal), 'ready');
  // Real incoming chat includes our own echo, not a new interaction epoch.
  const echoed = { ...read, replying: true, epoch: 8,
    lines: [...read.lines, { seq: 6, own: true, name: '主播', text: '收到' }] };
  await update(echoed);
  assert.equal(await page.evaluate(() => window.keptRow.isConnected && window.keptAvatar.isConnected
    && document.activeElement === window.keptField), true);
  await page.waitForFunction(() => !document.querySelector('#send').disabled);
  await page.locator('#send').click();
  assert.equal(await page.evaluate(() => document.activeElement === window.keptField), true);
  assert.equal(await page.locator('#msg').inputValue(), '');
  assert.equal(await page.evaluate(() => window.signal), 'ready');
  assert.deepEqual(await page.evaluate(() => window.sent[1]), { text: '第二条', epoch: 8 });
  await page.waitForFunction(() => !document.querySelector('#send').disabled);
  await page.evaluate(() => { window.signal = ''; window.rejectSend = true; });
  await page.locator('button.row').first().click();
  await page.fill('#msg', '草稿');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.querySelector('#tip').textContent.includes('发送失败'));
  assert.equal(await page.locator('#msg').inputValue(), '草稿');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => window.signal === 'leave');
  // Return via Esc, hotkey, or clicking the game: ownership changes, not the live session.
  const compact = { ...read, lines: echoed.lines.slice(-5), shortcut: 'Alt+K' };
  const expanded = { ...compact, lines: echoed.lines, replying: true };
  await update({ ...compact, epoch: 10 });
  assert.equal(await page.locator('#msg').isEnabled(), false);
  assert.equal(await page.locator('.row').count(), 5);
  assert.equal(await page.locator('#compose').evaluate(el => el.getAnimations().length), 0);
  await update({ ...expanded, epoch: 11 });
  assert.equal(await page.locator('#msg').inputValue(), '草稿');
  assert.equal(await page.locator('#who').textContent(), '回复 用户0');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'msg');
  assert.match(await page.locator('#exitHint').textContent(), /Alt \+ K/);
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.evaluate(() => {
    window.fades = [];
    document.querySelector('#compose').addEventListener('transitionrun', e => {
      if (e.propertyName === 'opacity') window.fades.push(!e.currentTarget.hidden);
    });
  });
  await update({ ...compact, epoch: 12 });
  assert.equal(await page.locator('#chat').evaluate(el => getComputedStyle(el).pointerEvents), 'none');
  await page.waitForFunction(() => window.fades.includes(false));
  await page.evaluate(async () => Promise.allSettled(document.querySelector('#compose').getAnimations().map(a => a.finished)));
  await update({ ...expanded, epoch: 13 });
  await page.waitForFunction(() => window.fades.includes(true));
  assert.equal(await page.locator('#msg').inputValue(), '草稿');
  assert.equal(await page.evaluate(() => window.keptAvatar.isConnected && window.keptRow.isConnected), true);
  assert.equal(await page.locator('#chat').evaluate(el => el.getAnimations().length), 0);
  // A failed send with a new line in progress keeps both drafts, even if the
  // streamer has switched back to the game before the error arrives.
  await page.evaluate(() => { window.rejectSend = false; window.deferSend = true; });
  await page.keyboard.press('Enter');
  await page.keyboard.insertText('下一条');
  await update({ ...compact, epoch: 14 });
  await page.evaluate(() => window.failSend());
  await update({ ...expanded, epoch: 15 });
  assert.equal(await page.locator('#msg').inputValue(), '下一条');
  await page.locator('#recover').click();
  assert.equal(await page.locator('#msg').inputValue(), '草稿');
  assert.equal(await page.locator('#who').textContent(), '回复 用户0');
  await page.locator('#recover').click();
  assert.equal(await page.locator('#msg').inputValue(), '下一条');
  await update(null);
  assert.equal(await page.locator('#chat').isVisible(), false);
  assert.equal(await page.locator('#msg').inputValue(), '');
  assert.equal(await page.locator('.row').count(), 0);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await update({ ...read, epoch: 16, draftId: 'live-2', replying: true });
  assert.equal(await page.locator('#recover').isVisible(), false);
  assert.equal(await page.locator('#msg').inputValue(), '');
  assert.equal(await page.locator('#mention').isVisible(), false);
  await page.setViewportSize({ width: 384, height: 688 });
  await page.goto(`${origin}/overlay.html`);
  await page.waitForFunction(() => window.drawerAction === 'ready');
  assert.equal(await page.locator('#chatHint').innerText(), 'Alt + K 回复弹幕');
  await page.evaluate(() => window.captureUpdate({ payload: { nvidia: true, recording: true, recordingElapsedMs: 2000 } }));
  assert.equal(await page.locator('#record').evaluate(el => el.disabled), true);
  assert.equal(await page.locator('#save').evaluate(el => el.disabled), true);
  assert.equal(await page.locator('#encoder').textContent(), 'NVIDIA App 正在录制');
  await page.evaluate(() => window.captureUpdate({ payload: { nvidia: false } }));
  assert.equal(await page.locator('#record').evaluate(el => el.disabled), false);
  await page.locator('#liveChat').click();
  assert.equal(await page.evaluate(() => window.drawerAction), 'chat');
  assert.deepEqual(errors, []);
} catch (error) {
  if (process.env.GITHUB_ACTIONS) {
    const reason = String(error.stack || error).slice(0, 1200).replaceAll('%', '%25').replaceAll('\r', '%0D').replaceAll('\n', '%0A');
    console.error(`::error file=tests/overlay.mjs::${reason}`);
  }
  throw error;
} finally {
  await browser?.close();
  await server.close();
}
