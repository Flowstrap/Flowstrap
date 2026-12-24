// End-to-end checks and visual screenshots for dedicated Accounts page, Home quick switcher, and RB-Linker linking.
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
  assert.equal(await page.locator('#badgeAccounts').textContent(), '2');

  // Open Hero account menu -> navigate to dedicated Accounts page
  await page.locator('#heroAccountBtn').click();
  await page.waitForSelector('#heroAccountMenu [data-manage-accounts]');
  await page.locator('#heroAccountMenu [data-manage-accounts]').click();
  await page.waitForSelector('#page-accounts.active');
  assert.equal(await page.locator('#topBarTitle').textContent(), '启动账号');
  assert.equal(await page.locator('#desktopNav [data-page="accounts"]').getAttribute('aria-current'), 'page');
  assert.equal(await page.locator('#accountsStatTotal').textContent(), '2');
  assert.equal(await page.locator('#accountsStatStatus').textContent(), '1/2');
  assert.equal(await page.locator('#accountsStatLinker').textContent(), '独立凭据');
  assert.equal(await page.locator('#accountsList .account-card').count(), 2);
  assert.equal(await page.locator('#accountsDialog').count(), 0, 'legacy accountsDialog should be removed');

  if (screenshotDir) {
    await fs.mkdir(screenshotDir, { recursive: true });
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-dark.png') });
  }

  // Test search & filter chips
  await page.locator('#accountsSearch').fill('bob');
  await page.waitForFunction(() => document.querySelectorAll('#accountsList .account-card').length === 1);
  await page.locator('#accountsSearch').fill('does-not-exist');
  await page.waitForSelector('#accountsClearFiltersBtn');
  await page.locator('#accountsClearFiltersBtn').click();
  await page.waitForFunction(() => document.querySelectorAll('#accountsList .account-card').length === 2);

  await page.locator('#accountsFilterChips m3e-filter-chip[data-filter="group:测试"]').click();
  await page.waitForFunction(() => document.querySelectorAll('#accountsList .account-card').length === 1);
  await page.locator('#accountsFilterChips m3e-filter-chip[data-filter="all"]').click();
  await page.waitForFunction(() => document.querySelectorAll('#accountsList .account-card').length === 2);

  // Open Add Account dialog -> test official login trigger + manual cookie clears input
  await page.locator('#accountsOpenAddBtn').click();
  await page.waitForSelector('#addAccountDialog[open]');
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
  assert.equal(await page.locator('#badgeAccounts').textContent(), '3');

  // Verify RB-Linker linked account updates Accounts page live
  await page.locator('#accountsJumpLinker').click();
  await page.waitForSelector('#page-integrations.active');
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
  await page.locator('#rbSave').click();
  await page.waitForFunction(() => window.__linkerSaves.length === 1);
  const saveArg = await page.evaluate(() => window.__linkerSaves[0]);
  assert.equal(saveArg.linkedAccountId, 'acc-2002');
  assert.equal(saveArg.account, null);

  await page.locator('#desktopNav [data-page="accounts"]').click();
  await page.waitForSelector('#page-accounts.active');
  assert.equal(await page.locator('#accountsStatLinker').textContent(), 'BobAlt');
  assert.ok(await page.locator('#accountsList .account-tag.is-linker').count() === 1, 'linked account badge should show');
  assert.equal(await page.locator('#accountsHeroAddBtn').count(), 0, 'hero card should not duplicate add button');

  if (screenshotDir) {
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-linked-dark.png') });
    await page.locator('#accountsLinkerExplain').scrollIntoViewIfNeeded();
    await page.waitForTimeout(100);
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-bottom-dark.png') });
    await page.evaluate(() => { document.querySelector('.scroll-area').scrollTop = 0; });
    await page.evaluate(() => {
      document.querySelector('m3e-theme')?.setAttribute('scheme', 'light');
    });
    await page.waitForTimeout(180);
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-light.png') });

    await page.setViewportSize({ width: 960, height: 680 });
    await page.waitForTimeout(150);
    const overflow960 = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
    assert.equal(overflow960, false, 'unexpected horizontal overflow at 960x680');
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-light-960.png') });

    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(150);
    const overflow390 = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
    assert.equal(overflow390, false, 'unexpected horizontal overflow at 390x844');
    await page.screenshot({ path: path.join(screenshotDir, 'accounts-page-mobile-390.png') });

    await page.setViewportSize({ width: 1280, height: 820 });
    await page.waitForTimeout(100);
  }

  // Verify launching from an account card only sends accountId inside request, never cookie
  await page.locator('[data-acc-launch="acc-1001"]').click();
  await page.waitForFunction(() => window.__launches.length === 1);
  const launchCall = await page.evaluate(() => window.__launches[0]);
  assert.equal(launchCall.request?.accountId, 'acc-1001');
  assert.ok(!JSON.stringify(launchCall).includes('dummy-cookie'));

  assert.equal(errors.length, 0, `Unexpected page errors: ${errors.join('; ')}`);
  console.log('accounts page e2e checks passed');
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.httpServer.close(resolve));
}
