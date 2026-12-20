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

  await page.setViewportSize({ width: 384, height: 307 });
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
  assert.equal(await page.locator('.row img').count(), 0);
  assert.equal(await page.locator('#chat').evaluate(el => getComputedStyle(el).pointerEvents), 'none');
  assert.equal(await page.locator('#msg').isEnabled(), false);
  await page.setViewportSize({ width: 384, height: 442 });
  await update({ ...read, replying: true, epoch: 8 });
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
