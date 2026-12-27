import { aboutPage } from './about.js';
import { seeds } from '../seeds.js';
import { buildStructuredData, escapeAttr, serializeJsonLd } from '../seo.js';
import { changelogPage, mobileChangelog } from './changelog.js';
import { mobilePage, mobileRepo } from './mobile.js';
import { icon } from './icons.js';
import { logo, preview, recentGame, tide } from './preview.js';
import { zh } from '../locales/zh.js';
import { en } from '../locales/en.js';
import { mobileCopy } from '../locales/mobile.js';

const repo = 'https://github.com/Flowstrap/Flowstrap';
const communityGithub = 'https://github.com/Flowstrap';
const qqGroup = 'https://qm.qq.com/q/bBTqDm2XL2';
const afdian = 'https://afdian.com/a/Yatmt';
const afdianLeaflet = 'https://afdian.com/leaflet?slug=Yatmt';
const releases = `${repo}/releases`;
const guide = `${repo}/blob/main/docs/GUIDE.md`;
const issues = `${repo}/issues`;
const discussions = `${repo}/discussions`;
const pulls = `${repo}/pulls`;
const hrefs = { zh: '/', en: '/en/' };
const link = (url, label, cls = '') => `<a href="${url}" class="${cls}" rel="noopener noreferrer">${url === afdian ? icon('afdian') : ''}${label}${icon('external')}</a>`;
const currentPage = (page, target) => page === target ? ' aria-current="page"' : '';
const mobileNavLink = (home, t, page) => `<a href="${home}mobile/"${currentPage(page, 'mobile')}>${t.mobileNav}</a>`;
const changelogNavLink = (home, t, page) => `<a href="${home}changelog/"${currentPage(page, 'changelog')}>${t.changelog}</a>`;
const downloadLink = (home, t) => `<a class="button primary" href="${home}download/">${icon('windows')}${t.get}</a>`;
const brand = (home, mobile) => `<a class="wordmark" href="${home}">${logo()}Flowstrap${mobile ? '<span class="mobile-brand">Mobile</span>' : ''}</a>`;
const shot = (id, label = '') => `<span class="shot shot-${id}" ${label ? `role="img" aria-label="${label}"` : 'aria-hidden="true"'}></span>`;
const keys = (...names) => `<span class="keys">${names.map(k=>`<kbd>${k}</kbd>`).join(' + ')}</span>`;

function inline(text, t, home) {
  const values = {
    overlay: keys('Alt','F'), save: keys('Alt','Shift','S'), fallback: keys('Alt','Shift','F'),
    guide: `<a href="${guide}" rel="noopener noreferrer">${t.guide}</a>`, issues: `<a href="${issues}" rel="noopener noreferrer">GitHub Issues</a>`,
    discussions: `<a href="${discussions}" rel="noopener noreferrer">GitHub Discussions</a>`, pulls: `<a href="${pulls}" rel="noopener noreferrer">Pull Request</a>`,
    afdian: `<a href="${afdian}" rel="noopener noreferrer">${t.afdian}</a>`,
    author: `<a href="${communityGithub}" rel="noopener noreferrer">GitHub (@Flowstrap)</a>`,
    qq: `<a href="${qqGroup}" rel="noopener noreferrer">${t.qqGroup}</a>`,
    download: `<a href="${home}download/">${t.downloadLink}</a>`,
  };
  return text.replace(/\{(\w+)\}/g, (_, key) => values[key]);
}

function mobileLinks(t, home, page) {
  const base = home + 'mobile/';
  const item = (slug, label) => `<a href="${base}${slug ? slug+'/' : ''}"${currentPage(page, slug ? 'mobile/'+slug : 'mobile')}>${label}</a>`;
  return [
    item('', t === zh ? '概览' : 'Overview'),
    `<a href="${base}#mobile-features">${t.features}</a>`,
    item('guide', t.guide), item('changelog', t.changelog), item('about', t.about),
    `<a href="${home}">Windows</a>`,
  ];
}

function header(t, home, alternate, page, mobile) {
  const download = mobile ? 'mobile/download' : 'download';
  return `<a class="skip" href="#content">${t.skip}</a>
    <header class="top"><div class="nav-wrap">
      <div class="identity">${brand(mobile ? home + 'mobile/' : home, mobile)}${mobile ? '' : `<a class="version" hidden href="${releases}"></a>`}</div>
      <nav aria-label="${t.navigation}">
        <button class="tool menu-trigger" type="button" popovertarget="navigation" aria-controls="navigation" aria-label="${t.menu}">${icon('menu')}</button>
        <ul id="navigation" popover="auto">
          ${mobile ? [...mobileLinks(t, home, page), link(mobileRepo,'GitHub')].map(a => `<li>${a}</li>`).join('') : `
          <li><a href="${home}#features">${t.features}</a></li><li>${mobileNavLink(home,t,page)}</li><li><a href="${home}#faq">${t.faq}</a></li>
          <li>${changelogNavLink(home,t,page)}</li>
          <li>${link(guide,t.guide)}</li><li>${link(repo,'GitHub')}</li><li><a href="${home}about/"${currentPage(page, 'about')}>${t.about}</a></li>`}
          <li class="mobile-download"><a href="${home}${download}/"${currentPage(page, download)}>${t.download}${icon('download')}</a></li>
        </ul>
      </nav>
      <div class="nav-tools"><a id="language" class="tool" aria-label="${t.other}" href="${alternate}" hreflang="${t===zh?'en':'zh-CN'}">${icon('globe')}<span>${t.short}</span></a>
        <button class="tool theme-toggle" type="button" hidden><span class="light-only">${icon('moon')}<span class="sr">${t.toDark}</span></span><span class="dark-only">${icon('sun')}<span class="sr">${t.toLight}</span></span></button>
        <a class="button primary nav-download" href="${home}${download}/"${currentPage(page, download)}>${icon('download')}${t.download}</a>
      </div>
    </div></header>`;
}

function footer(t, home, page, mobile) {
  return `<footer><div class="wrap">
    <div class="foot-row">${brand(mobile ? home + 'mobile/' : home, mobile)}<nav aria-label="${t.footer}">
      ${mobile ? `${mobileLinks(t, home, page).join('')}${link(mobileRepo+'/discussions',t.discussionsLabel)}${link(mobileRepo+'/issues',t.report)}${link(mobileRepo+'/releases',t.versions)}` : `
      ${mobileNavLink(home,t,page)}${link(guide,t.guide)}${link(discussions,t.discussionsLabel)}${link(issues,t.report)}
      ${changelogNavLink(home,t,page)}<a href="${home}about/">${t.about}</a>${link(releases,t.versions)}${link(`${repo}#许可`,t.license)}`}
    </nav><div class="foot-social">
      <a class="social-icon" href="${communityGithub}" rel="noopener noreferrer" aria-label="${t.authorGithub}" title="${t.authorGithub}">${icon('github')}</a>
      <a class="social-icon" href="${qqGroup}" rel="noopener noreferrer" aria-label="${t.qqGroup}" title="${t.qqGroup}">${icon('qq')}</a>
      <a class="social-icon is-sponsor" href="${afdian}" rel="noopener noreferrer" aria-label="${t.afdian}" title="${t.afdian}">${icon('afdian')}</a>
    </div></div>
    <div class="smallprint"><span>© ${new Date().getUTCFullYear()} <a href="${communityGithub}" rel="noopener noreferrer">${t.communityName}</a></span><span>${t.disclaimer}</span></div>
  </div></footer>`;
}

function featureArt(id, t, alt) {
  const styles = [['m3e','M3E'],['fluent','Fluent'],['vista','Vista'],['minimal',t.minimal]];
  const art = {
    style: `<div class="launch-shots">${styles.map(([key,label],i)=>`<div data-window="${key}" ${i?'hidden':''}>${shot(key,`${label} ${alt}`)}</div>`).join('')}</div>
      <div class="segments" role="group" aria-label="${alt}" hidden>${styles.map(([key,label],i)=>`<button type="button" data-style="${key}" aria-pressed="${!i}">${icon('check')}${label}</button>`).join('')}</div>`,
    launch: `<div class="join-frame" role="img" aria-label="${alt}">${shot('join')}<div class="recents">${t.recent}${recentGame(t)}${recentGame(t,true)}</div></div>`,
    mods: `<div class="mods-frame" role="img" aria-label="${alt}">${shot('fonts')}${shot('flags')}</div>`,
    overlay: `<div class="overlay-frame">${shot('overlay',alt)}</div>`,
    replay: `<div class="replay-scene" role="img" aria-label="${alt}"><img src="/art/valley.svg" alt="" loading="lazy" width="840" height="510"><div class="island">${logo()}<div><b>${t.saved}</b><small>${t.simulated}</small></div>${icon('checkCircle')}</div></div>
        <button type="button" class="button demo" hidden>${icon('replay')}${t.demo}</button>`,
    integrations: `<div class="integration-frame" role="img" aria-label="${alt}"><div>${icon('hub')}Discord${shot('discord')}</div><div>${icon('film')}Bilibili${shot('linker')}</div></div>`,
  };
  return `<div class="art">${art[id]}</div>`;
}

function features(t,home) {
  const badges = {style:['palette','7-sided-cookie'], launch:['play','slanted'], mods:['puzzle','sunny'], overlay:['gamepad','4-leaf-clover'],replay:['replay','arch'],integrations:['hub','12-sided-cookie']};
  const rows = Object.entries(t.sections).map(([id,[label,title,body,alt]])=>{
    const [glyph,shape]=badges[id];
    return `<article class="feature ${id}" id="${id}">
      <div class="feature-copy"><div class="eyeline"><m3e-shape name="${shape}">${icon(glyph)}</m3e-shape>${label}</div>
        <h3>${title}</h3><p>${inline(body,t,home)}</p>
        ${id==='replay'?`<p class="requirement">${t.clipHint} ${link(`${guide}#即时回放与持续录制ffmpeg`,t.capture)}</p>`:''}
      </div>
      ${featureArt(id,t,alt)}
    </article>`;
  }).join('');
  return `<section class="features wrap" id="features"><h2 class="section-title">${t.featuresTitle}<svg viewBox="0 0 50 50" aria-hidden="true"><path d="M8 22 12 5M19 29 35 13M26 40 46 37"/></svg></h2>${rows}</section>`;
}

function landing(t, home) {
  return `<section class="hero wrap"><div class="intro">
    <h1 id="content" tabindex="-1">Flowstrap<svg aria-hidden="true" viewBox="0 0 232 26" fill="none"><path d="M4 20C28 10 70 11 99 15C144 22 177 18 228 5" stroke="currentColor" stroke-width="8" stroke-linecap="round"/></svg></h1>
    <p>${t.intro.map(line=>`<span>${line}</span>`).join('')}</p>
    <div class="actions">${downloadLink(home,t)}<a class="button tonal" href="${repo}">${icon('github')}GitHub</a></div>
    <div class="platform">${t.platform} <a class="platform-link" href="${home}mobile/">${t.alsoAndroid}</a></div>
    </div>${preview(t)}</section>
    ${features(t,home)}
    <section class="faq wrap" id="faq" aria-labelledby="questions"><div><h2 id="questions">${t.faq}</h2>${link(issues,t.report,'text-link')}</div>
      <div class="questions">${t.questions.map(([q,a],i)=>`<details ${!i?'open':''}><summary>${icon('chevronDown')}${q}</summary><p>${inline(a,t,home)}</p></details>`).join('')}</div>
    </section>
    <section class="project-note wrap" aria-labelledby="project-note-title">
      <div class="project-note-copy">
        <h2 id="project-note-title">${t.projectNoteTitle}</h2>
        <p>${inline(t.projectNoteBody,t,home)}</p>
      </div>
      <div class="afdian-embed">
        <iframe src="${afdianLeaflet}" title="${t.afdianEmbedTitle}" width="640" height="200" scrolling="no" loading="lazy" referrerpolicy="strict-origin-when-cross-origin"></iframe>
      </div>
      <div class="actions">
        <a class="button tonal" href="${home}about/#credits">${icon('users')}${t.credits}</a>
        <a class="button primary" href="${afdian}" rel="noopener noreferrer">${icon('afdian')}${t.sponsorLabel}${icon('external')}</a>
        <a class="button tonal" href="${qqGroup}" rel="noopener noreferrer">${icon('qq')}${t.qqGroupLabel}${icon('external')}</a>
        <a class="button tonal" href="${communityGithub}" rel="noopener noreferrer">${icon('github')}${t.authorGithub}${icon('external')}</a>
        ${link(discussions,t.discussionsLabel,'button tonal')}
        ${link(issues,t.report,'button tonal')}
        ${link(pulls,t.prLabel,'button tonal')}
      </div>
    </section>
    <div class="endcap wrap">${logo()}<b>Flowstrap</b>${downloadLink(home,t)}</div>`;
}

function releaseBlock(d, preview = false) {
  const channel = preview ? 'preview' : 'stable';
  const title = preview ? 'preview-title' : 'release-title';
  return `<section id="${channel}-release" class="release-block" aria-labelledby="${title}" ${preview?'hidden':''}>
    <h2 aria-live="polite" id="${title}">${preview?'':d.loading}</h2>
    <p class="release-description"></p>
    ${preview ? `<p id="preview-warning">${d.previewWarning}</p>` : ''}
    <div class="actions">
      ${preview ? `<a id="preview-asset" class="button primary" aria-describedby="preview-warning" hidden>${icon('download')}${d.previewDirect}</a>` : `
        <a id="asset" class="button primary" hidden>${icon('download')}${d.direct}</a>
        <button id="retry" type="button" class="button primary" hidden>${icon('refresh')}${d.retry}</button>
        <a id="build-guide" class="button primary" href="${repo}#快速构建" hidden>${icon('book')}${d.build}</a>`}
      <a class="button tonal proxy-asset" hidden rel="noreferrer noopener" referrerpolicy="no-referrer" aria-describedby="${title} ${channel}-proxy-note">${icon('gauge')}${d.proxy}</a>
    </div>
    <p class="proxy-note" id="${channel}-proxy-note" hidden>${d.proxyNote}</p>
    <div class="hash" hidden><b>SHA-256</b><code></code><button type="button" class="tool" aria-label="${d.copy}" aria-describedby="${title}">${icon('copy')}</button><span role="status"></span></div>
    <div class="release-links">
      <a hidden class="text-link release-notes" aria-describedby="${title}">${d.release}${icon('external')}</a>
      ${link(releases,'GitHub Releases','text-link all-releases')}
    </div>
  </section>`;
}

function downloadPage(t, home) {
  const d = t.downloads;
  return `<section class="download-hero wrap"><div class="release">
      <h1 id="content" tabindex="-1">${d.title}</h1>
      <div class="system">${icon('windows')}${d.subtitle}</div>
      <div id="release-panel" data-status="loading">
        ${releaseBlock(d)}
        ${releaseBlock(d,true)}
      </div>
      <noscript><style>#release-panel{display:none}</style><a class="text-link" href="${releases}">${d.offline}</a></noscript>
      <div class="download-alt-links">
        <a class="text-link" href="${home}changelog/">${t.changelog}</a>
        <a class="text-link" href="${home}mobile/download/">${t.mobileDownloadLink}</a>
        ${link(afdian, t.sponsorLabel, 'text-link')}
      </div>
    </div>
    <div class="setup-illustration">${tide()}${shot('installer',d.installerAlt)}</div></section>
    <section class="install wrap"><h2>${d.instructions}</h2>
      <ol>${d.steps.map(([title,description])=>`<li><div><h3>${title}</h3><p>${description}</p></div></li>`).join('')}</ol>
      ${link(`${repo}/blob/main/installer/README.md`,d.more,'text-link')}
    </section>`;
}

export function renderPage(language, page, origin) {
  const t = language==='zh' ? zh : en;
  const home = hrefs[language];
  const mobile = page === 'mobile' || page.startsWith('mobile/');
  const m = mobileCopy[language];
  const mobileContent = () => mobilePage(language, page, home + 'mobile/');
  const slug = page === 'home' ? '' : `${page}/`;
  const about = () => aboutPage(language, mobile, t, mobile ? mobileRepo : repo);
  const { title, description, render } = {
    about: { title: t.about + ' Flowstrap', description: t.description, render: about },
    'mobile/about': { title: t.about + ' Flowstrap Mobile', description: t.mobileDescription, render: about },
    home: { title: t.homeTitle, description: t.description, render: () => landing(t, home) },
    mobile: { title: t.mobileTitle, description: t.mobileDescription, render: mobileContent },
    'mobile/download': { title: m.seo.downloadTitle, description: m.seo.downloadDescription, render: mobileContent },
    'mobile/guide': { title: m.seo.guideTitle, description: m.seo.guideDescription, render: mobileContent },
    'mobile/changelog': { title: m.seo.changelogTitle, description: m.seo.changelogDescription, render: () => mobileChangelog(language) },
    download: { title: t.downloadTitle, description: t.downloadDescription, render: () => downloadPage(t, home) },
    changelog: { title: t.changelogTitle, description: t.changelogDescription, render: () => changelogPage(language) },
  }[page];
  const other=language==='zh'?'en':'zh', alternate=hrefs[other]+slug;
  const url=origin+home+slug;
  const ogImageAlt=mobile ? m.seo.ogImageAlt : t.ogImageAlt;
  const structuredData=buildStructuredData(language, page, origin, { title, description, url });
  return `<!doctype html>
<html lang="${t.lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <meta name="color-scheme" content="light dark">
  <link id="site-icon" rel="icon" href="/brand/flowstrap-light.svg" type="image/svg+xml">
  <script>
    (() => {
      const root=document.documentElement, seeds=${JSON.stringify(seeds)};
      let seed, scheme;
      try { seed=localStorage.getItem('flowstrap:seed'); scheme=localStorage.getItem('flowstrap:scheme'); } catch {}
      if (scheme==='dark'||scheme==='light') root.dataset.scheme=document.querySelector('meta[name=color-scheme]').content=scheme;
      root.dataset.seed=seeds.includes(seed)?seed:seeds[0];
      root.style.setProperty('--seed',root.dataset.seed);
      root.dataset.mode=root.dataset.scheme||(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light');
      document.getElementById('site-icon').href='/screenshots/'+root.dataset.seed.slice(1).toLowerCase()+'-'+root.dataset.mode+'/icon.svg';
    })();
  </script>
  <title>${escapeAttr(title)}</title>
  <meta name="description" content="${escapeAttr(description)}">
  <meta name="robots" content="index, follow, max-image-preview:large, max-snippet:-1, max-video-preview:-1">
  <meta name="author" content="Flowstrap Community">
  <meta name="application-name" content="${mobile ? 'Flowstrap Mobile' : 'Flowstrap'}">
  ${origin?`<link rel="canonical" href="${url}"><meta property="og:url" content="${url}">`:''}
  <link vite-ignore rel="alternate" hreflang="zh-CN" href="${origin}/${slug}">
  <link vite-ignore rel="alternate" hreflang="en" href="${origin}/en/${slug}">
  <link vite-ignore rel="alternate" hreflang="x-default" href="${origin}/${slug}">
  <meta property="og:type" content="website"><meta property="og:site_name" content="Flowstrap">
  <meta property="og:title" content="${escapeAttr(title)}"><meta property="og:description" content="${escapeAttr(description)}">
  <meta property="og:locale" content="${t.locale}"><meta property="og:locale:alternate" content="${language==='zh'?'en_US':'zh_CN'}">
  <meta property="og:image" content="${origin}/brand/share.png">
  <meta property="og:image:width" content="1200"><meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="${escapeAttr(ogImageAlt)}">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:title" content="${escapeAttr(title)}">
  <meta name="twitter:description" content="${escapeAttr(description)}">
  <meta name="twitter:image" content="${origin}/brand/share.png">
  <meta name="twitter:image:alt" content="${escapeAttr(ogImageAlt)}">
  <script type="application/ld+json">${serializeJsonLd(structuredData)}</script>
  <link rel="preload" href="/fonts/inter.woff2" as="font" type="font/woff2" crossorigin>
  ${language==='zh'?'<link rel="preload" href="/fonts/notosanssc.woff2" as="font" type="font/woff2" crossorigin>':''}
  <link rel="stylesheet" href="/src/styles/main.css">
  ${page.endsWith('about') ? '<link rel="stylesheet" href="/src/styles/about.css">' : ''}
  ${mobile ? '<link rel="stylesheet" href="/src/styles/mobile.css">' : ''}
  ${page.endsWith('changelog') ? '<link rel="stylesheet" href="/src/styles/changelog.css">' : ''}
  <script type="module" src="/src/scripts/site.js"></script>
</head>
<body data-page="${page}">
  ${header(t,home,alternate,page,mobile)}
  <main>${render()}</main>
  ${footer(t,home,page,mobile)}
  ${page === 'download' ? `<script type="application/json" id="messages">${JSON.stringify(t.downloads)}</script>` : ''}
  ${page === 'mobile/download' ? `<script type="application/json" id="mobile-messages">${JSON.stringify(mobileCopy[language].downloads)}</script>` : ''}
</body></html>`;
}
