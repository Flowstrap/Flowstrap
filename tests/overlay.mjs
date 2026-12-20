// Exercise the packaged pages, never a real account, game or Bilibili endpoint.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { preview } from 'vite';

const server = await preview({ preview: { host: '127.0.0.1', port: 0, open: false } });
const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
const errors = [];
let browser;
try {
  browser = await chromium.launch({ channel: 'msedge' });
  const page = await browser.newPage({ viewport: { width: 1280, height: 820 }, reducedMotion: 'reduce' });
  page.setDefaultTimeout(10000);
  page.on('pageerror', error => { errors.push(error.message); console.error(error.message); });
  await page.goto(origin);
  await page.locator('#desktopNav [data-page="integrations"]').click();
  const config = () => page.evaluate(() => window.FlowstrapAPI.getConfig());
  assert.equal((await config()).keepInBackground, false);
  await page.locator('#swKeepInBackground').click();
  assert.equal((await config()).keepInBackground, true);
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
  // The launcher checks the persisted channel on startup. Simulate an old
  // check finishing after a switch and a staged package being superseded.
  const launcher = await browser.newPage({ viewport: { width: 960, height: 680 }, reducedMotion: 'reduce' });
  launcher.setDefaultTimeout(10000);
  launcher.on('pageerror', error => { errors.push(error.message); console.error(error.message); });
  await launcher.addInitScript(() => {
    let channel = 'alpha';
    window.channelWrites = [];
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') {
          if (args.event === 'flowstrap:app-update-progress') window.updateProgress = args.handler;
          return 1;
        }
        if (cmd === 'load_backend_state') return { config: { appUpdateChannel: channel } };
        if (cmd === 'plugin:window|is_maximized') return false;
        if (cmd === 'rb_linker_get_config') return { config: {} };
        if (cmd === 'rb_linker_status') return { running: false };
        if (cmd === 'roblox_storage') return { path: 'D:/Roblox', bytes: 1024 };
        if (cmd === 'configure_overlay') return;
        if (cmd === 'set_app_update_channel') {
          if (window.failSave) throw new Error('保存失败');
          window.channelWrites.push(args.channel);
          channel = args.channel;
          return;
        }
        if (cmd === 'check_app_update') {
          const result = { managed: true, staged: channel !== 'stable', release: {
            channel, published: channel !== 'stable', currentVersion: '0.1.6-alpha', latestVersion: '0.1.7-alpha'
          }};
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
  await launcher.locator('#desktopNav [data-page="deployment"]').click();
  const channelButton = value => launcher.locator(`#appUpdateChannel m3e-button[value="${value}"]`);
  assert.equal(await channelButton('alpha').evaluate(el => el.selected), true);
  await channelButton('alpha').press('ArrowRight');
  await launcher.waitForFunction(() => document.querySelector('#appUpdateStatusLine').textContent.includes('暂未发布正式版'));
  await launcher.evaluate(() => window.finishOldCheck());
  assert.equal(await launcher.locator('#installAppUpdateBtn').isVisible(), false);
  assert.match(await launcher.locator('#appUpdateStatusLine').innerText(), /暂未发布正式版/);
  await channelButton('daily').click();
  await launcher.locator('#installAppUpdateBtn').waitFor();
  assert.match(await launcher.locator('#appChannelHint').innerText(), /GitHub Actions/);
  await channelButton('stable').click();
  await launcher.locator('#installAppUpdateBtn').waitFor({ state: 'hidden' });
  await launcher.evaluate(() => { window.failSave = true; });
  await channelButton('daily').click();
  assert.equal(await channelButton('stable').evaluate(el => el.selected), true);
  assert.deepEqual(await launcher.evaluate(() => window.channelWrites), ['stable', 'daily', 'stable']);
  const saved = await launcher.evaluate(() => window.FlowstrapAPI.getConfig());
  assert.deepEqual([saved.appUpdateChannel, saved.deployment.channel], ['stable', 'LIVE']);
  assert.ok(await launcher.locator('#appUpdateSettings').evaluate(el => el.scrollWidth <= el.clientWidth));
  await launcher.close();

  await page.setViewportSize({ width: 384, height: 276 });
  await page.addInitScript(() => {
    window.sent = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') { window.refreshChat = args.handler; return 1; }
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
    epoch: 7, replying: false, avatars: true, opacity: 85, shortcut: 'Alt+J',
    theme: { scheme: 'dark', color: '#00AEC9', variant: 'expressive', contrast: 'standard' },
    lines: Array.from({ length: 5 }, (_, seq) => ({ seq: seq + 1, name: `用户${seq}`, text: '<img src=x>', moderator: !seq })),
  };
  await update(read);
  await page.locator('#chat').waitFor();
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
  await page.setViewportSize({ width: 384, height: 442 });
  await update({ ...read, replying: true, epoch: 8, opacity: 36, theme: { ...read.theme, scheme: 'light', contrast: 'high' } });
  assert.deepEqual(await alpha(), ['rgba(0, 0, 0, 0)', '0.36', '1']);
  assert.equal(await page.evaluate(() => document.activeElement.id), 'msg');
  await page.locator('button.row').last().click();
  await page.fill('#msg', '收到');
  await page.dispatchEvent('#msg', 'compositionstart');
  await page.locator('#compose').evaluate(form => form.requestSubmit());
  assert.deepEqual(await page.evaluate(() => window.sent), []);
  await page.dispatchEvent('#msg', 'compositionend');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => window.signal === 'leave');
  assert.deepEqual(await page.evaluate(() => window.sent), [{ text: '@用户4 收到', epoch: 8 }]);
  await update({ ...read, replying: true, epoch: 9 });
  await page.evaluate(() => { window.signal = ''; window.rejectSend = true; });
  await page.fill('#msg', '草稿');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.querySelector('#tip').textContent.includes('发送失败'));
  assert.equal(await page.locator('#msg').inputValue(), '草稿');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => window.signal === 'leave');
  await update(null);
  assert.equal(await page.locator('#chat').isVisible(), false);
  assert.equal(await page.locator('#msg').inputValue(), '');
  assert.equal(await page.locator('.row').count(), 0);
  await page.setViewportSize({ width: 384, height: 688 });
  await page.goto(`${origin}/overlay.html`);
  await page.waitForFunction(() => window.drawerAction === 'ready');
  assert.equal(await page.locator('#chatHint').innerText(), 'Alt + K 回复弹幕');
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
