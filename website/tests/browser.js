import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { preview } from 'vite';
import { chromium } from 'playwright-core';
import { history } from '../src/locales/changelog.js';
import { seeds } from '../src/seeds.js';

const server = await preview({preview:{host:'127.0.0.1',port:0,open:false}});
const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
const output = 'test-results';
await mkdir(output,{recursive:true});
let browser;
const errors = [];
const changelogPaths = ['/changelog/', '/en/changelog/'];
const mobilePaths = ['/mobile/', '/en/mobile/'].flatMap(base => ['', 'about/', 'guide/', 'download/', 'changelog/'].map(part => base+part));
const paths = ['/','/en/','/about/','/en/about/',...mobilePaths,'/download/','/en/download/',...changelogPaths];
const entryId = ({version,run}) => run ? `daily-${version.split('#').at(-1)}` : `v${version}`;
const fixtures = {
  unpublished: {status:'unpublished'},
  missing: {status:'missing',tag:'v1.2.3',page:'https://github.com/Flowstrap/Flowstrap/releases/tag/v1.2.3'},
  ready: {status:'ready',tag:'v1.2.3',page:'https://github.com/Flowstrap/Flowstrap/releases/tag/v1.2.3',
    published:'2026-12-12T10:00:00Z',bytes:20012900,sha256:'b4'.repeat(32),
    url:'https://github.com/Flowstrap/Flowstrap/releases/download/v1.2.3/Flowstrap_1.2.3_x64-setup.exe'},
  error: {status:'error'},
};
const alpha = {status:'ready', tag:'v0.1.1-alpha',page:'https://github.com/Flowstrap/Flowstrap/releases/tag/v0.1.1-alpha',
  published:'2026-12-18T23:04:04Z',bytes:66623339,sha256:'ae'.repeat(32),
  url:'https://github.com/Flowstrap/Flowstrap/releases/download/v0.1.1-alpha/Flowstrap_0.1.1-alpha_x64-setup.exe'};
const mobileDaily = {
  status:'ready', tag:'v0.1.0-alpha.1+daily.23.1.2026-12-24',
  name:'flowstrap-android-v0.1.0-alpha.1+daily.23.1.2026-12-24.zip',
  published:'2026-12-23T21:53:50Z', bytes:13534779, sha256:'d4'.repeat(32),
  url:'https://nightly.link/Flowstrap/Flowstrap-Mobile/actions/artifacts/17709807891.zip',
  page:'https://github.com/Flowstrap/Flowstrap-Mobile/actions/runs/51445959834', archive:true,
};
const mobilePreview = {
  status:'ready', tag:'v0.2.0-alpha.1', name:'flowstrap-universal-v0.2.0-alpha.1.apk',
  published:'2026-12-22T12:00:00Z', bytes:19456789, sha256:'e5'.repeat(32),
  url:'https://github.com/Flowstrap/Flowstrap-Mobile/releases/download/v0.2.0-alpha.1/flowstrap-universal-v0.2.0-alpha.1.apk',
  page:'https://github.com/Flowstrap/Flowstrap-Mobile/releases/tag/v0.2.0-alpha.1',
};
const mobileStable = {
  status:'ready', tag:'v1.0.0', name:'flowstrap-universal-v1.0.0.apk',
  published:'2026-12-23T08:00:00Z', bytes:18999888, sha256:'f6'.repeat(32),
  url:'https://github.com/Flowstrap/Flowstrap-Mobile/releases/download/v1.0.0/flowstrap-universal-v1.0.0.apk',
  page:'https://github.com/Flowstrap/Flowstrap-Mobile/releases/tag/v1.0.0',
};
const mobileFixtures = {
  dailyOnly: { status:'unpublished', daily:mobileDaily },
  all: { ...mobileStable, preview:mobilePreview, daily:mobileDaily },
  unpublished: { status:'unpublished' },
  error: { status:'error' },
  ready: mobileStable,
};
async function create(width, height, colorScheme='light', reducedMotion='reduce', state='unpublished', preview, mobileState='dailyOnly') {
  const page=await browser.newPage({viewport:{width,height},colorScheme,reducedMotion});
  page.setDefaultTimeout(5500);
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',msg=>{if(msg.type()==='error' && !msg.text().includes('502'))errors.push(msg.text())});
  await page.route('**/api/supporters',route=>route.fulfill({json:{status:'ready',names:['xiaoph','小满','Rain','长昵称'.repeat(12),'Ariel'],supporters:[{name:'xiaoph',robloxUsername:'xiaopppphao',robloxUserId:4676750029,avatarUrl:'https://flowstrap.app/supporters/4676750029.png'},{name:'小满'},{name:'Rain'},{name:'长昵称'.repeat(12)},{name:'Ariel'}]}}));
  await page.route('**/api/release',route=>{
    const response=fixtures[state];
    if(state==='error')state='ready';
    return route.fulfill({json:{...response,preview},status:response.status==='error'?502:200});
  });
  await page.route('**/api/mobile-release',route=>{
    const response=mobileFixtures[mobileState];
    if(mobileState==='error')mobileState='ready';
    return route.fulfill({json:response,status:response.status==='error'?502:200});
  });
  await page.route('https://afdian.com/leaflet*',route=>route.fulfill({
    contentType:'text/html; charset=utf-8',
    body:'<!doctype html><title>Afdian</title><body style="margin:0;height:200px;background:#fff"></body>',
  }));
  return page;
}
async function open(page,path) {
  const result=await page.goto(origin+path);
  assert.equal(result.status(),200,path);
  await page.waitForSelector('.theme-toggle');
  await page.evaluate(async()=>{
    const pictures=[...document.images];
    await Promise.all(pictures.map(img=>{img.loading='eager';return img.decode()}));
    await document.fonts.ready;
  });
}
async function checkLayout(page) {
  const {width}=page.viewportSize();
  const issues=await page.evaluate(()=>{
    const issues=[];
    if (document.documentElement.scrollWidth>innerWidth) issues.push('horizontal overflow');
    for (const el of document.querySelectorAll('.nav-wrap,.pane,.compact,.rail,.segments,.colors, .window .stats>div,.join-frame,.mods-frame,.integration-frame,.release,.actions,.intro,.feature-copy,summary,.hash,footer,.changelog,.log-entry')) {
      if(!el.offsetWidth)continue;
      if (el.scrollWidth>el.clientWidth+1 || el.scrollHeight>el.clientHeight+1) issues.push(`${el.className}: ${el.scrollWidth}/${el.clientWidth} ${el.scrollHeight}/${el.clientHeight}`);
    }
    for (const el of document.querySelectorAll('a, button, summary')) {
      if (el.classList.contains('skip') || !el.offsetWidth)continue;
      const rect = el.getBoundingClientRect();
      if (rect.right>innerWidth+1 || rect.left< -1)issues.push('out of view: '+el.outerHTML.slice(0,80));
    }
    return issues;
  });
  assert.deepEqual(issues,[],`${width} ${page.url()}: ${issues.join(', ')}`);
}
async function checkTheme(page, seed, mode, {requireShots=true}={}) {
  const dir = '/screenshots/' + seed.slice(1).toLowerCase() + '-' + mode + '/';
  const result = await page.evaluate(async () => {
    const app = document.querySelector('#preview-theme');
    if (app) await app.updateComplete;
    const items = [...document.querySelectorAll('.logo,.shot')];
    const urls = new Set(items.map(el=>getComputedStyle(el).backgroundImage));
    await Promise.all([...urls].map(async url=>{
      const image = new Image();
      image.src = url.split('"')[1];
      await image.decode();
    }));
    return {
      favicon:document.querySelector('link[rel=icon]').getAttribute('href'),
      logos:items.filter(i=>i.matches('.logo')).map(el=>getComputedStyle(el).backgroundImage),
      shots:items.filter(i=>i.matches('.shot')).map(el=>getComputedStyle(el).backgroundImage),
      checked:document.querySelector('input:checked')?.value,
      primary:getComputedStyle(document.querySelector('.nav-download')).backgroundColor,
      launch:app && getComputedStyle(document.querySelector('.launch-action b')).backgroundColor,
    };
  });
  assert.equal(result.favicon,dir+'icon.svg');
  assert.ok(result.logos.length>=2 && result.logos.every(url=>url.includes(result.favicon)), 'all logos must match the favicon');
  if(requireShots) assert.ok(result.shots.length>0, 'expected component screenshots');
  assert.ok(result.shots.every(url=>url.includes(dir)), 'all component screenshots must match the active palette');
  if(result.launch) assert.equal(result.checked,seed);
  return result;
}
async function checkChangelog(page,path,mode) {
  const log = page.locator('.changelog');
  assert.ok(await log.isVisible(),path);
  assert.equal(await page.locator(`#navigation a[href="${path}"]`).getAttribute('aria-current'),'page');
  assert.equal(await page.locator('html').getAttribute('data-mode'),mode);
  await checkTheme(page,seeds[0],mode,{requireShots:false});
  const entries = await log.locator('.log-entry').evaluateAll(nodes=>nodes.map(el=>({
    id:el.id, heading:el.querySelector('h2')?.textContent.trim(),
    time:el.querySelector('time')?.textContent.trim(), source:el.querySelector('a.log-source')?.href,
  })));
  assert.deepEqual(entries.map(entry=>entry.id).sort(),history.map(entryId).sort(),path);
  for(const entry of entries) {
    assert.ok(entry.heading && entry.time,`${path}#${entry.id}: missing heading or date`);
    assert.equal(new URL(entry.source).origin,'https://github.com',entry.id);
  }
  assert.ok(await log.locator('a[download][href]:not([href=""])').count(),`${path}: missing image download`);
}
async function checkLogLink(page,path,id) {
  await page.waitForURL(origin+path+'#'+id);
  await page.waitForSelector('.theme-toggle');
  await page.waitForFunction(id=>{
    const target=document.querySelector('.changelog .log-entry:target');
    if(target?.id!==id || document.querySelector('#language').hash!==location.hash) return false;
    const rect=target.getBoundingClientRect();
    return rect.top<innerHeight && rect.bottom>0;
  },id);
  assert.equal(await page.locator(`#navigation a[href="${path}"]`).getAttribute('aria-current'),'page');
}
async function audit(page) {
  if(!await page.evaluate(()=>Boolean(window.axe))) await page.addScriptTag({path:'node_modules/axe-core/axe.min.js'});
  const violations=await page.evaluate(async()=>{
    const result=await window.axe.run(document,{runOnly:{type:'tag',values:['wcag2a','wcag2aa','wcag21a','wcag21aa','wcag22aa']}});
    return result.violations.map(v=>[v.id,v.nodes.slice(0,3).map(n=>[n.target,n.failureSummary])]);
  });
  if(violations.length)errors.push(JSON.stringify([page.url(),violations]));
}
async function screenshot(page,name,fullPage=false) {
  await page.screenshot({path:`${output}/${name}.png`,fullPage,animations:'disabled'});
}
try {
  browser=await chromium.launch(process.env.CHROME_BIN?{executablePath:process.env.CHROME_BIN}:{channel:'chrome'});
  {
    const page = await create(360,800,'dark');
    await open(page,'/mobile/');
    assert.equal(await page.locator('#mobile-release-panel, #permissions, #mobile-faq').count(),0);
    await page.click('.menu-trigger');
    await page.click('#navigation a[href="/mobile/changelog/"]');
    await page.click('.log-index a[href="#friends"]');
    await page.click('#language');
    await page.waitForURL(origin+'/en/mobile/changelog/#friends');
    await page.click('.menu-trigger');
    await page.click('#navigation a[href="/en/mobile/download/"]');
    await page.waitForSelector('#mobile-release-panel[data-status=daily]');
    await page.goto(origin+'/mobile/#mobile-download');
    await page.waitForURL(origin+'/mobile/download/#mobile-download');
    await page.waitForSelector('#mobile-daily-asset');
    await page.locator('footer .foot-social').screenshot({path:output+'/afdian-dark.png'});
    await page.close();
  }
  for(const [w,h] of [[1920,1080],[1440,940],[1280,830],[1024,820],[960,970],[768,1024],[390,844],[360,800],[320,720]]) {
    const mode=w===1280||w===360?'dark':'light';
    const page=await create(w,h,mode);
    for (const path of paths) {
      await open(page,path);
      assert.equal(await page.locator('html').getAttribute('lang'),path.startsWith('/en/')?'en':'zh-CN');
      assert.equal(await page.locator('h1').count(),1);
      assert.equal(await page.locator('footer .is-sponsor .afdian-icon').count(),1);
      if(path.endsWith('/about/')) {
        await page.waitForSelector('#supporters li');
        assert.equal(await page.locator('#supporters li').count(),5);
        assert.equal(await page.locator('#supporters li bdi').first().innerText(),'xiaoph');
        assert.equal(await page.locator('#supporters li.has-avatar img').count(),1);
      }
      if(changelogPaths.includes(path)) await checkChangelog(page,path,mode);
      if(mobilePaths.includes(path)) {
        assert.equal(await page.locator(`#navigation a[href="${path}"]`).getAttribute('aria-current'),'page');
        assert.equal(await page.locator('html').getAttribute('data-mode'),mode);
        await checkTheme(page,seeds[0],mode,{requireShots:false});
      }
      await checkLayout(page);
      if(w===1440||w===360) await audit(page);
      if([1440,1280,390].includes(w) && !path.includes('en/')) {
        const file = (path.slice(1,-1)||'home')+'-'+w;
        await screenshot(page,file);
        if(w!==1280)await screenshot(page,file+'-full',true);
      }
    }
    await page.close();
    console.log(`${w}px: ${paths.length} layouts OK`);
  }
  {
    const page=await create(390,844);
    const [zh,en]=changelogPaths;
    const upcoming = await create(360,800,'dark','reduce','unpublished',{
      ...alpha, tag:'v0.2.0-alpha', published:'2099-01-01T00:00:00Z',
    });
    await open(upcoming,zh);
    assert.equal(await upcoming.locator('.log-new a').getAttribute('href'),'https://github.com/Flowstrap/Flowstrap/releases/tag/v0.2.0-alpha');
    await checkLayout(upcoming);
    await upcoming.close();
    await open(page,'/download/');
    await page.click('.menu-trigger');
    await page.locator(`#navigation a[href="${zh}"]`).click();
    await page.waitForURL(origin+zh);
    await page.waitForSelector('.theme-toggle');
    assert.equal(await page.isVisible('#navigation'),false);
    for(const [from,to,entry] of [[zh,en,history.find(item=>!item.run)],[en,zh,history.find(item=>item.run)]]) {
      const id=entryId(entry);
      await page.locator(`.changelog .log-index a[href="#${id}"]`).click();
      await checkLogLink(page,from,id);
      await page.click('#language');
      await checkLogLink(page,to,id);
      await page.click('.menu-trigger');
      await page.locator(`#navigation a[href="${to}"][aria-current="page"]`).waitFor();
      await page.keyboard.press('Escape');
      await page.locator('#navigation').waitFor({state:'hidden'});
    }
    await page.close();
    console.log('Mobile changelog menu, release and daily anchors across languages OK');
  }
  {
    const page=await create(1366,900);
    await open(page,'/');
    const colors=new Set(), buttons=new Set();
    for (const mode of ['dark','light']) {
      await page.emulateMedia({colorScheme:mode});
      await page.waitForFunction(mode=>document.documentElement.dataset.mode===mode,mode);
      for(const radio of await page.locator('input[name=seed]').all()) {
        await radio.check();
        const rendered=await checkTheme(page,await radio.inputValue(),mode);
        colors.add(rendered.launch);
        buttons.add(rendered.primary);
        await audit(page);
      }
    }
    assert.equal(colors.size,16,'every seed and scheme must change the rendered launch control');
    assert.equal(buttons.size,16,'every seed and scheme must change the site buttons');
    await page.keyboard.press('ArrowLeft');
    assert.equal(await page.locator('input:checked').inputValue(),'#0F766E');
    await page.locator('input[name=seed]').nth(1).check();
    await checkTheme(page,'#6750A4','light');
    await screenshot(page,'preview-purple');
    await page.locator('.theme-toggle').click();
    assert.equal(await page.evaluate(()=>document.querySelector('#preview-theme').isDark),true);
    assert.match(await page.locator('.shot').first().evaluate(el=>getComputedStyle(el).backgroundImage),/6750a4-dark\/windows\.webp/);
    await page.reload();
    assert.equal(await page.locator('html').getAttribute('data-scheme'),'dark');
    await checkTheme(page,'#6750A4','dark');
    await page.locator('.theme-toggle').click();
    assert.equal(await page.locator('html').getAttribute('data-scheme'),null);
    await page.emulateMedia({colorScheme:'dark'});
    await page.waitForFunction(()=>document.querySelector('#preview-theme').isDark);
    await page.emulateMedia({colorScheme:'light'});
    for (const id of ['minimal','vista','fluent','m3e']) {
      await page.click(`[data-style=${id}]`);
      assert.equal(await page.locator('[data-window]:visible').getAttribute('data-window'),id);
    }
    await page.click('.demo');
    await page.locator('summary').nth(2).focus();
    await page.keyboard.press('Enter');
    assert.equal(await page.locator('details[open]').count(),2);
    await page.keyboard.press('Space');
    assert.equal(await page.locator('details[open]').count(),1);
    await page.locator('#navigation a[href="/#faq"]').click();
    await page.locator('#language').click();
    await page.waitForURL(origin+'/en/#faq');
    await checkTheme(page,'#6750A4','light');
    await page.click('.nav-download');
    await page.waitForURL(origin+'/en/download/');
    await page.click('#language');
    await page.waitForURL(origin+'/download/');
    await checkTheme(page,'#6750A4','light');
    await page.close();
    console.log('8 palettes, system + pinned scheme, splash styles, keyboard, FAQ, routes OK');
  }
  {
    const page=await create(390,840,'dark','no-preference');
    await open(page,'/');
    await page.click('.menu-trigger');
    await page.waitForSelector('#navigation:popover-open');
    await page.keyboard.press('Escape');
    assert.equal(await page.isVisible('#navigation'),false);
    await page.click('.menu-trigger');
    await page.click('#navigation a[href="/#features"]');
    await page.waitForURL(origin+'/#features');
    assert.equal(await page.isVisible('#navigation'),false);
    await page.click('.demo');
    assert.ok(await page.locator('.island').evaluate(el=>el.getAnimations().length>0));
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.setViewportSize({width:1280,height:820});
    await page.waitForSelector('.menu-trigger',{state:'hidden'});
    await page.emulateMedia({forcedColors:'active'});
    await checkLayout(page);
    await page.close();
    console.log('narrow menu, animation, resize and forced colors OK');
  }
  for(const state of Object.keys(fixtures)) {
    const page=await create(390,844,'light','reduce',state);
    await open(page,'/download/');
    await page.waitForSelector(`[data-status=${state}]`);
    await checkLayout(page);
    assert.equal(await page.isVisible('#asset'),state==='ready');
    assert.equal(await page.isVisible('#stable-release .proxy-asset'),state==='ready');
    assert.equal(await page.isVisible('#build-guide'),state==='unpublished');
    if(state==='error') {await page.click('#retry');await page.waitForSelector('[data-status=ready]')}
    if(state==='ready'||state==='error') {
      assert.equal(await page.locator('#asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(fixtures.ready.url)}`);
      assert.equal(await page.locator('#stable-release .proxy-asset').getAttribute('href'),fixtures.ready.url);
      assert.equal(await page.locator('#stable-release .hash code').textContent(),fixtures.ready.sha256);
      await page.evaluate(()=>Object.defineProperty(navigator,'clipboard',{value:{writeText: async value=>window.testDigest=value}}));
      await page.click('.hash button');
      assert.equal(await page.evaluate(()=>window.testDigest),fixtures.ready.sha256);
      await page.setViewportSize({width:990,height:840});
      await checkLayout(page);
    }
    await page.close();
  }
  console.log('All 4 download states + retry and checksum OK');
  for (const state of ['unpublished','missing','ready']) {
    const page=await create(360,800,'light','reduce',state,alpha);
    for (const path of ['/download/','/en/download/']) {
      await open(page,path);
      const both=state==='ready';
      await page.waitForSelector('#preview-asset');
      assert.equal(await page.isVisible('#asset'),both);
      assert.equal(await page.isVisible('#build-guide'),false);
      assert.equal(await page.locator('.all-releases:visible').count(),1);
      assert.equal(await page.locator('#preview-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(alpha.url)}`);
      const proxy=page.locator('#preview-release .proxy-asset');
      assert.equal(await proxy.getAttribute('href'),alpha.url);
      assert.equal(await proxy.getAttribute('referrerpolicy'),'no-referrer');
      assert.equal(await proxy.innerText(),path.startsWith('/en/')?'GitHub direct':'GitHub 直连');
      assert.equal(await page.locator('#preview-asset').innerText(),path.startsWith('/en/')?'Download preview':'下载测试版');
      assert.equal(await page.locator('#preview-release .release-notes').getAttribute('href'),alpha.page);
      assert.ok((await page.locator('#preview-title').innerText()).includes(alpha.tag));
      assert.equal(await page.locator('#preview-release .hash code').textContent(),alpha.sha256);
      await page.evaluate(()=>Object.defineProperty(navigator,'clipboard',{value:{writeText:async value=>window.testDigest=value}}));
      await page.click('#preview-release .hash button');
      assert.equal(await page.evaluate(()=>window.testDigest),alpha.sha256);
      if (both) {
        assert.equal(await page.locator('#asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(fixtures.ready.url)}`);
        assert.equal(await page.locator('#stable-release .proxy-asset').getAttribute('href'),fixtures.ready.url);
        await page.click('#stable-release .hash button');
        assert.equal(await page.evaluate(()=>window.testDigest),fixtures.ready.sha256);
      }
      await checkLayout(page);
      await audit(page);
      await page.setViewportSize({width:1440,height:940});
      await checkLayout(page);
      await page.setViewportSize({width:360,height:800});
    }
    await page.close();
  }
  console.log('Preview-only and dual-channel downloads, localized labels, links and independent checksums OK');
  for (const invalid of [{sha256:null},{url:alpha.url+'?extra=1'},{url:alpha.url.replace('github.com','other.example')}]) {
    const page=await create(320,720,'light','reduce','unpublished',{...alpha,...invalid});
    await open(page,'/download/');
    await page.waitForSelector('#preview-asset');
    assert.equal(await page.isVisible('.proxy-asset'), false);
    assert.equal(await page.locator('.proxy-asset[href]').count(),0);
    await page.close();
  }
  {
    const page=await create(1440,940,'light','reduce');
    await open(page,'/mobile/');
    await page.locator('#tab-tablet').click();
    assert.equal(await page.locator('#tab-tablet').getAttribute('aria-selected'),'true');
    assert.equal(await page.locator('[data-panel="tablet"]').getAttribute('hidden'),null);
    assert.equal(await page.locator('[data-panel="phone"]').getAttribute('hidden'),'until-found');
    await screenshot(page,'mobile-tablet-1440');
    await page.keyboard.press('ArrowLeft');
    assert.equal(await page.locator('#tab-phone').getAttribute('aria-selected'),'true');
    assert.equal(await page.evaluate(()=>document.activeElement?.id),'tab-phone');
    await page.keyboard.press('End');
    assert.equal(await page.locator('#tab-tablet').getAttribute('aria-selected'),'true');
    await page.keyboard.press('Home');
    assert.equal(await page.locator('#tab-phone').getAttribute('aria-selected'),'true');

    const colors=new Set(), buttons=new Set();
    for (const mode of ['dark','light']) {
      await page.emulateMedia({colorScheme:mode});
      await page.waitForFunction(mode=>document.documentElement.dataset.mode===mode,mode);
      for (const radio of await page.locator('input[name=seed]').all()) {
        await radio.check();
        const rendered=await checkTheme(page,await radio.inputValue(),mode,{requireShots:false});
        colors.add(rendered.launch);
        buttons.add(rendered.primary);
        await audit(page);
      }
    }
    assert.equal(colors.size,16,'every seed and scheme must change mobile launch control');
    assert.equal(buttons.size,16,'every seed and scheme must change mobile site buttons');

    await page.click('[data-mode-choice="auto"]');
    assert.equal(await page.isVisible('[data-friend-state="auto"]'),true);
    assert.equal(await page.isVisible('[data-friend-state="manual"]'),false);
    assert.equal(await page.locator('[data-friend-shape]').getAttribute('name'),'sunny');
    await page.click('[data-mode-choice="manual"]');
    assert.equal(await page.isVisible('[data-friend-state="manual"]'),true);
    assert.equal(await page.locator('[data-friend-shape]').getAttribute('name'),'8-leaf-clover');

    const gap = await page.evaluate(() => document.querySelector('.project-note').getBoundingClientRect().top - document.querySelector('#m-friends').getBoundingClientRect().bottom);
    assert.ok(gap >= 48);
    await page.click('#m-friends .feature-copy a.guide-link');
    await page.waitForURL(origin+'/mobile/guide/');
    await screenshot(page,'mobile-permissions-1440');
    await page.click('.nav-download');
    await page.waitForURL(origin+'/mobile/download/');
    await screenshot(page,'mobile-download-1440');

    await page.goto(origin+'/mobile/#permissions');
    await page.waitForURL(origin+'/mobile/guide/#permissions');
    await page.waitForSelector('.theme-toggle');
    await page.click('#language');
    await page.waitForURL(origin+'/en/mobile/guide/#permissions');
    assert.equal(await page.locator('#navigation a[href="/en/mobile/guide/"]').getAttribute('aria-current'),'page');
    await page.close();

    const motionPage=await create(1440,940,'light','no-preference');
    await open(motionPage,'/mobile/');
    await motionPage.click('[data-mobile-demo]');
    assert.ok(await motionPage.locator('.mobile-island').evaluate(el=>el.getAnimations().length>0));
    await motionPage.close();
    console.log('Mobile tabs, keyboard, 16 palettes, demos and language anchors OK');
  }
  for (const state of ['dailyOnly','all','unpublished','error']) {
    const page=await create(390,844,'light','reduce','unpublished',undefined,state);
    await open(page,'/mobile/download/');
    const expectedStatus=state==='dailyOnly'?'daily':state==='all'?'ready':state;
    await page.waitForSelector(`#mobile-release-panel[data-status=${expectedStatus}]`);
    await checkLayout(page);
    if (state==='dailyOnly') {
      assert.equal(await page.isVisible('#mobile-stable-release'),false);
      assert.equal(await page.isVisible('#mobile-daily-release'),true);
      assert.equal(await page.locator('#mobile-daily-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(mobileDaily.url)}`);
      assert.equal(await page.locator('#mobile-daily-release .proxy-asset').getAttribute('href'),mobileDaily.url);
      assert.equal(await page.locator('#mobile-daily-release .proxy-asset').getAttribute('referrerpolicy'),'no-referrer');
      await page.evaluate(()=>Object.defineProperty(navigator,'clipboard',{value:{writeText:async v=>window.testDigest=v}}));
      await page.click('#mobile-daily-release .hash button');
      assert.equal(await page.evaluate(()=>window.testDigest),mobileDaily.sha256);
    } else if (state==='all') {
      assert.equal(await page.isVisible('#mobile-stable-release'),true);
      assert.equal(await page.isVisible('#mobile-preview-release'),true);
      assert.equal(await page.isVisible('#mobile-daily-release'),true);
      assert.equal(await page.locator('#mobile-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(mobileStable.url)}`);
      assert.equal(await page.locator('#mobile-stable-release .proxy-asset').getAttribute('href'),mobileStable.url);
      assert.equal(await page.locator('#mobile-preview-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(mobilePreview.url)}`);
      assert.equal(await page.locator('#mobile-preview-release .proxy-asset').getAttribute('href'),mobilePreview.url);
      assert.equal(await page.locator('#mobile-preview-release .proxy-asset').getAttribute('referrerpolicy'),'no-referrer');
      assert.equal(await page.locator('#mobile-daily-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(mobileDaily.url)}`);
      assert.equal(await page.locator('#mobile-daily-release .proxy-asset').getAttribute('href'),mobileDaily.url);
    } else if (state==='unpublished') {
      assert.equal(await page.isVisible('#mobile-build-guide'),true);
      assert.equal(await page.isVisible('#mobile-asset'),false);
    } else if (state==='error') {
      await page.click('#mobile-retry');
      await page.waitForSelector('#mobile-release-panel[data-status=ready]');
      assert.equal(await page.locator('#mobile-asset').getAttribute('href'),`https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(mobileStable.url)}`);
    }
    await page.close();
  }
  console.log('Mobile download states (daily, all, unpublished, error+retry) OK');
  assert.deepEqual(errors,[]);
  console.log('No JS/console errors or axe WCAG A/AA violations in audited views.');
} finally {
  await browser?.close();
  server.httpServer.close();
}
