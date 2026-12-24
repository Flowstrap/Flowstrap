// End-to-end checks and visual screenshots for Home launch account switcher, dialogs, and RB-Linker account linking.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { preview } from 'vite';

const screenshotDir = process.env.FLOWSTRAP_SCREENSHOT_DIR || '';

async function makeAvatarPng(page, bg, label) {
  return page.evaluate(({ bg, label }) => {
    const c = document.createElement('canvas');
    c.width = 150;
    c.height = 150;
    const ctx = c.getContext('2d');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, 150, 150);
    ctx.fillStyle = '#FFFFFF';
    ctx.font = 'bold 68px sans-serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(label, 75, 78);
    return c.toDataURL('image/png');
  }, { bg, label });
}

const server = await preview({ preview: { host: '127.0.0.1', port: 0, open: false } });
const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
const errors = [];
let browser;

try {
  browser = await chromium.launch({ channel: process.env.FLOWSTRAP_TEST_BROWSER || 'msedge' });
  const page = await browser.newPage({ viewport: { width: 1280, height: 820 }, reducedMotion: 'reduce' });
  page.setDefaultTimeout(10000);
  page.on('pageerror', error => {
    errors.push(error.message);
    console.error('PAGEERROR:', error.message);
  });

  await page.goto('about:blank');
  const avatarA = await makeAvatarPng(page, '#00AEC9', 'A');
  const avatarB = await makeAvatarPng(page, '#B56B78', 'B');

  await page.addInitScript(({ avatarA, avatarB }) => {
    window.__launches = [];
    window.__linkerSaves = [];
    window.__addedCookies = [];
    window.__loginOpened = 0;

    let accounts = [
      {
        id: 'acc-1001',
        userId: 1001,
        username: 'alice_dev',
        displayName: 'Alice',
        note: '主号',
        group: '日常',
        status: 'valid',
        statusMessage: '',
        avatar: avatarA,
        lastVerifiedAt: '2026-12-24T01:00:00Z',
        lastUsedAt: '2026-12-24T01:10:00Z',
        isDefault: true
      },
      {
        id: 'acc-2002',
        userId: 2002,
        username: 'bob_alt',
        displayName: 'BobAlt',
        note: '小号',
        group: '测试',
        status: 'expired',
        statusMessage: '登录已失效，请重新登录或更新凭据',
        avatar: avatarB,
        lastVerifiedAt: '2026-12-23T12:00:00Z',
        lastUsedAt: null,
        isDefault: false
      }
    ];

    let linker = {
      config: {
        biliRoomId: 12345,
        autoAccept: false,
        sendFeedback: false,
        robloxNetworkMode: 'system',
        relayProcessName: 'RobloxPlayerLauncher.exe'
      },
      hasAccount: true,
      linkedAccountId: ''
    };

    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: callback => callback,
      async invoke(cmd, args) {
        if (cmd === 'plugin:event|listen') return 1;
        if (cmd === 'plugin:window|is_maximized') return false;
        if (cmd === 'load_backend_state') {
          return { config: { themeMode: 'dark', seedColor: '#00AEC9' }, mods: [], recentGames: [], cacheItems: [], fastFlags: {} };
        }
        if (cmd === 'roblox_storage') return { path: 'D:/Roblox', bytes: 1024 };
        if (cmd === 'configure_overlay') return;
        if (cmd === 'check_app_update') return { managed: true, staged: false, release: { channel: 'alpha', published: false, currentVersion: '0.1.7-alpha', latestVersion: '0.1.7-alpha', updateAvailable: false } };
        if (cmd === 'accounts_list') return accounts.map(a => ({ ...a }));
        if (cmd === 'accounts_set_default') {
          accounts = accounts.map(a => ({ ...a, isDefault: args.id ? a.id === args.id : false }));
          return accounts.map(a => ({ ...a }));
        }
        if (cmd === 'accounts_refresh') return accounts.map(a => ({ ...a }));
        if (cmd === 'accounts_update_meta') {
          accounts = accounts.map(a => a.id === args.id ? { ...a, note: args.note, group: args.group } : a);
          return accounts.find(a => a.id === args.id);
        }
        if (cmd === 'accounts_remove') {
          accounts = accounts.filter(a => a.id !== args.id);
          return accounts.map(a => ({ ...a }));
        }
        if (cmd === 'accounts_open_login') {
          window.__loginOpened++;
          return;
        }
        if (cmd === 'accounts_add_cookie') {
          window.__addedCookies.push(args);
          const created = {
            id: 'acc-3003',
            userId: 3003,
            username: 'charlie_new',
            displayName: 'Charlie',
            note: args.note || '',
            group: args.group || '',
            status: 'valid',
            statusMessage: '',
            avatar: null,
            lastVerifiedAt: '2026-12-24T02:00:00Z',
            lastUsedAt: null,
            isDefault: Boolean(args.setDefault)
          };
          if (args.setDefault) accounts = accounts.map(a => ({ ...a, isDefault: false }));
          accounts.push(created);
          return created;
        }
        if (cmd === 'rb_linker_get_config') return { ...linker };
        if (cmd === 'rb_linker_save_config') {
          window.__linkerSaves.push(args);
          linker = { ...linker, config: args.config, linkedAccountId: args.linkedAccountId || '' };
          return { ...linker };
        }
        if (cmd === 'rb_linker_status') return { running: false };
        if (cmd === 'begin_launch') return;
        if (cmd === 'launch') {
          window.__launches.push(args);
          return;
        }
        return null;
      }
    };
  }, { avatarA, avatarB });

  await page.goto(origin);
  await page.waitForFunction(() => document.querySelector('#heroAccountBtn .hero-account-name')?.textContent?.trim() === 'Alice');

  if (screenshotDir) {
    await fs.mkdir(screenshotDir, { recursive: true });
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-home-dark.png') });
  }

  // Open Hero account menu -> open Manage Accounts dialog
  await page.locator('#heroAccountBtn').click();
  await page.waitForSelector('#heroAccountMenu [data-manage-accounts]');
  await page.locator('#heroAccountMenu [data-manage-accounts]').click();
  await page.waitForSelector('#accountsDialog[open]');
  assert.equal(await page.locator('#accountsList .account-card').count(), 2);

  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-dialog-dark.png') });
  }

  // Open Add Account dialog -> test official login trigger + manual cookie clears input
  await page.locator('#accountsOpenAddBtn').click();
  await page.waitForSelector('#addAccountDialog[open]');
  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-add-dialog-dark.png') });
  }

  await page.locator('#openOfficialLoginBtn').click();
  await page.waitForFunction(() => window.__loginOpened === 1);

  await page.locator('#addAccountManual summary').click();
  await page.locator('#addAccountCookie').fill('dummy-cookie-value-for-test');
  await page.locator('#addAccountNote').fill('新号');
  await page.locator('#addAccountGroup').fill('实验');
  await page.locator('#addAccountSubmitBtn').click();
  await page.waitForFunction(() => !document.getElementById('addAccountDialog')?.open);
  assert.equal(await page.locator('#addAccountCookie').inputValue(), '');
  assert.equal(await page.locator('#accountsList .account-card').count(), 3);

  // Close accounts dialog
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.getElementById('accountsDialog')?.open);

  // Verify RB-Linker linked account option works independently and hides independent cookie row
  await page.locator('#desktopNav [data-page="integrations"]').click();
  await page.locator('#rbEdit').click();
  await page.waitForSelector('#rbLinkedAccountRow');
  const optionCount = await page.locator('#rbLinkedAccount m3e-option').count();
  assert.equal(optionCount, 4, `expected independent + 3 accounts, got ${optionCount}`);
  await page.evaluate(() => {
    const sel = document.getElementById('rbLinkedAccount');
    sel.value = 'acc-2002';
    sel.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page.waitForFunction(() => document.getElementById('rbAccountRow')?.hidden === true);
  if (screenshotDir) {
    await page.locator('#rbLinkedAccountRow').scrollIntoViewIfNeeded();
    await page.waitForTimeout(100);
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-linker-dark.png') });
  }
  await page.locator('#rbSave').click();
  await page.waitForFunction(() => window.__linkerSaves.length === 1);
  const saveArg = await page.evaluate(() => window.__linkerSaves[0]);
  assert.equal(saveArg.linkedAccountId, 'acc-2002');
  assert.equal(saveArg.account, null);

  // Capture light mode home screenshot & 960x680 narrow home BEFORE clicking Launch
  await page.locator('#desktopNav [data-page="home"]').click();
  await page.evaluate(() => {
    document.querySelector('m3e-theme')?.setAttribute('scheme', 'light');
  });
  await page.waitForTimeout(180);
  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-home-light.png') });
    await page.setViewportSize({ width: 960, height: 680 });
    await page.waitForTimeout(150);
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-home-light-960.png') });
  }

  // Verify Launch only sends accountId inside request, never cookie or ticket
  await page.locator('#heroLaunchBtn').click();
  await page.waitForFunction(() => window.__launches.length === 1);
  const launchCall = await page.evaluate(() => window.__launches[0]);
  assert.equal(launchCall.request?.accountId, 'acc-1001');
  assert.ok(!JSON.stringify(launchCall).includes('dummy-cookie'));

  assert.equal(errors.length, 0, `Unexpected page errors: ${errors.join('; ')}`);
  console.log('accounts e2e checks passed');
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.httpServer.close(resolve));
}
