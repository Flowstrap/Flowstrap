import { seeds } from '../seeds.js';
import { mobileCopy } from '../locales/mobile.js';
import { zh } from '../locales/zh.js';
import { en } from '../locales/en.js';
import { icon } from './icons.js';
import { logo, tide } from './preview.js';

export const mobileRepo = 'https://github.com/Flowstrap/Flowstrap-Mobile';
const communityGithub = 'https://github.com/Flowstrap';
const qqGroup = 'https://qm.qq.com/q/bBTqDm2XL2';
const afdian = 'https://afdian.com/a/Yatmt';
const afdianLeaflet = 'https://afdian.com/leaflet?slug=Yatmt';
const mobileReleases = `${mobileRepo}/releases`;
const mobileIssues = `${mobileRepo}/issues`;
const mobileDiscussions = `${mobileRepo}/discussions`;
const mobilePulls = `${mobileRepo}/pulls`;
const desktopHref = { zh: '/download/', en: '/en/download/' };
const extLink = (url, label, cls = '') => `<a href="${url}" class="${cls}" rel="noopener noreferrer">${url === afdian ? icon('afdian') : ''}${label}${icon('external')}</a>`;

function phoneMockup(ui) {
  const navIcons = ['home', 'tune', 'flag', 'puzzle', 'palette'];
  return `<div class="phone-frame" aria-hidden="true">
    <div class="phone-body">
      <div class="phone-top">
        <span class="phone-brand">${logo()}<b>Flowstrap</b></span>
        <span class="phone-chip">${ui.client}</span>
      </div>
      <div class="phone-hero-card">
        <div class="phone-badges"><span>${ui.client} ${ui.version}</span><span class="tone">Root</span></div>
        <strong>${ui.edition}</strong>
        <small>${ui.summary}</small>
        <div class="launch-action"><b>${icon('play')}${ui.launch}</b><span>${icon('chevronDown')}</span></div>
      </div>
      <div class="phone-kpis">
        <div class="kpi kpi-1"><span>${ui.kpiFps[0]}<m3e-shape name="7-sided-cookie">${icon('gauge')}</m3e-shape></span><strong>${ui.kpiFps[1]}</strong><small>${ui.kpiFps[2]}</small></div>
        <div class="kpi kpi-2"><span>${ui.kpiFlags[0]}<m3e-shape name="4-leaf-clover">${icon('flag')}</m3e-shape></span><strong>${ui.kpiFlags[1]}</strong><small>${ui.kpiFlags[2]}</small></div>
        <div class="kpi kpi-3"><span>${ui.kpiMods[0]}<m3e-shape name="sunny">${icon('puzzle')}</m3e-shape></span><strong>${ui.kpiMods[1]}</strong><small>${ui.kpiMods[2]}</small></div>
        <div class="kpi kpi-4"><span>${ui.kpiHelper[0]}<m3e-shape name="arch">${icon('shield')}</m3e-shape></span><strong>${ui.kpiHelper[1]}</strong><small>${ui.kpiHelper[2]}</small></div>
      </div>
    </div>
    <div class="phone-nav">
      ${ui.nav.map((label, i) => `<span${i === 0 ? ' class="active"' : ''}><i class="nav-pill">${icon(navIcons[i])}</i><small>${label}</small></span>`).join('')}
    </div>
  </div>
  <div class="hud-float" aria-hidden="true">
    <div class="hud-pill">${logo()}<span>${ui.hudStats}</span><em>${ui.hudClock}</em></div>
    <div class="hud-sheet">
      <div class="hud-head"><b>${ui.hudPanel}</b><span>${ui.hudBadge}</span></div>
      <div class="hud-tiles">
        <span>${icon('lock')}${ui.hudLock}</span>
        <span>${icon('layers')}${ui.hudTile}</span>
      </div>
      <div class="hud-req">
        <div><b>${ui.friendName}</b><small>${ui.friendHandle}</small></div>
        <span class="accept">${ui.friendAccept}</span>
      </div>
    </div>
  </div>`;
}

function tabletMockup(ui) {
  const navIcons = ['home', 'tune', 'flag', 'puzzle', 'palette'];
  return `<div class="tablet-frame" aria-hidden="true">
    <div class="rail">
      ${logo()}
      <span class="rail-fab">${icon('play')}</span>
      ${ui.nav.map((label, i) => `<span${i === 0 ? ' class="active"' : ''}><i class="nav-pill">${icon(navIcons[i])}</i><small>${label}</small></span>`).join('')}
    </div>
    <div class="tablet-pane">
      <div class="tablet-bar">
        <b>${ui.nav[0]}</b>
        <span class="phone-chip">${ui.client}</span>
        <span class="phone-chip subtle">Root</span>
      </div>
      <div class="tablet-hero-card">
        <div>
          <div class="phone-badges"><span>${ui.client} ${ui.version}</span><span class="tone">Root</span></div>
          <strong>${ui.edition}</strong>
          <small>${ui.summary}</small>
        </div>
        <div class="launch-action"><b>${icon('play')}${ui.launch}</b><span>${icon('chevronDown')}</span></div>
      </div>
      <div class="tablet-grid">
        <div class="tablet-kpis">
          <div class="kpi kpi-1"><span>${ui.kpiFps[0]}<m3e-shape name="7-sided-cookie">${icon('gauge')}</m3e-shape></span><strong>${ui.kpiFps[1]}</strong><small>${ui.kpiFps[2]}</small></div>
          <div class="kpi kpi-2"><span>${ui.kpiFlags[0]}<m3e-shape name="4-leaf-clover">${icon('flag')}</m3e-shape></span><strong>${ui.kpiFlags[1]}</strong><small>${ui.kpiFlags[2]}</small></div>
          <div class="kpi kpi-3"><span>${ui.kpiMods[0]}<m3e-shape name="sunny">${icon('puzzle')}</m3e-shape></span><strong>${ui.kpiMods[1]}</strong><small>${ui.kpiMods[2]}</small></div>
          <div class="kpi kpi-4"><span>${ui.kpiHelper[0]}<m3e-shape name="arch">${icon('shield')}</m3e-shape></span><strong>${ui.kpiHelper[1]}</strong><small>${ui.kpiHelper[2]}</small></div>
        </div>
        <div class="tablet-side">
          <div class="side-card">
            <div class="side-head">${icon('gamepad')}<b>${ui.overlayTitle}</b></div>
            <small>${ui.overlayActive}</small>
            <div class="side-metrics">${ui.hudStats}</div>
          </div>
          <div class="side-card">
            <div class="side-head">${icon('users')}<b>${ui.friendTitle}</b><span class="side-count">1</span></div>
            <div class="side-req">
              <div><b>${ui.friendName}</b><small>${ui.friendHandle}</small></div>
              <span class="accept">${ui.friendAccept}</span>
              <span class="decline">${ui.friendDecline}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>`;
}

function devicePreview(m, t) {
  return `<div class="playground mobile-playground">
    <m3e-theme id="preview-theme" color="${seeds[0]}" scheme="auto" variant="expressive" motion="expressive" contrast="standard">
      <div class="device-tabs" role="tablist" aria-label="${m.layoutPicker}" data-device-tabs>
        <button type="button" role="tab" id="tab-phone" aria-selected="true" tabindex="0" data-device="phone">${icon('smartphone')}<span>${m.tabs.phone}</span>${icon('check', 'tab-check')}</button>
        <button type="button" role="tab" id="tab-tablet" aria-selected="false" tabindex="-1" data-device="tablet">${icon('tablet')}<span>${m.tabs.tablet}</span>${icon('check', 'tab-check')}</button>
      </div>
      <div class="device-panels">
        <div role="tabpanel" aria-labelledby="tab-phone" data-panel="phone">
          <div class="scene mobile-scene" role="img" aria-label="${m.phoneAlt}">
            ${tide()}
            <div aria-hidden="true">${phoneMockup(m.ui)}</div>
          </div>
        </div>
        <div role="tabpanel" aria-labelledby="tab-tablet" data-panel="tablet" hidden="until-found">
          <div class="scene mobile-scene tablet-scene" role="img" aria-label="${m.tabletAlt}">
            ${tide()}
            <div aria-hidden="true">${tabletMockup(m.ui)}</div>
          </div>
        </div>
      </div>
    </m3e-theme>
    <fieldset class="colors" hidden><legend class="sr">${t.colors}</legend>
      <span aria-hidden="true">${icon('palette')}${t.colors}</span>
      <div>${seeds.map((v, i) => `<label style="--sample:${v}"><input type="radio" name="seed" value="${v}" aria-label="${t.colorNames[i]}" ${i === 0 ? 'checked' : ''}><span>${icon('check')}</span></label>`).join('')}</div>
    </fieldset>
  </div>`;
}

function featureArt(id, ui, alt) {
  const art = {
    launch: `<div class="m-card m-launch" role="img" aria-label="${alt}">
      <div class="m-seg-pair" aria-hidden="true">
        <span class="active">${icon('check')}${ui.client}</span>
        <span>${ui.vng}</span>
      </div>
      <div class="m-join-row" aria-hidden="true">
        <span class="m-input">${ui.quickJoin}</span>
        <span class="m-pill-btn">${ui.join}</span>
      </div>
      <div class="m-recents" aria-hidden="true">
        <small>${ui.pinned}</small>
        <div class="m-seg-list">
          <div class="m-recent"><m3e-shape name="4-sided-cookie" class="m-thumb-shape"><img src="/art/valley.svg" alt="" width="40" height="40"></m3e-shape><div><b>${ui.recent1[0]}</b><small>${ui.recent1[1]}</small></div><span>${ui.join}</span></div>
          <div class="m-recent"><m3e-shape name="flower" class="m-thumb-shape"><img src="/art/city.svg" alt="" width="40" height="40"></m3e-shape><div><b>${ui.recent2[0]}</b><small>${ui.recent2[1]}</small></div><span>${ui.join}</span></div>
        </div>
      </div>
    </div>`,
    engine: `<div class="m-card m-engine" role="img" aria-label="${alt}">
      <div class="m-preset-row" aria-hidden="true">
        <span>${ui.presets[0]}</span>
        <span>${ui.presets[1]}</span>
        <span class="active">${icon('check')}${ui.presets[2]}</span>
      </div>
      <div class="m-stat-box" aria-hidden="true">
        <div><small>${ui.kpiFps[0]}</small><strong>200</strong></div>
        <div><small>Render</small><strong>Vulkan</strong></div>
      </div>
      <div class="m-badge-row" aria-hidden="true">
        <span class="m-status-chip">${icon('shield')}${ui.syncBadge}</span>
        <span class="m-status-chip tone">${icon('flag')}${ui.allowlist}</span>
      </div>
    </div>`,
    mods: `<div class="m-card m-mods" role="img" aria-label="${alt}">
      <div class="m-font-box" aria-hidden="true">
        <strong>${ui.fontSample}</strong>
        <small>${ui.fontMeta}</small>
      </div>
      <div class="m-seg-list" aria-hidden="true">
        <div class="m-mod-row"><m3e-shape name="6-sided-cookie" class="m-mod-shape">${icon('puzzle')}</m3e-shape><span>${ui.modPack}</span><em>Root</em></div>
        <div class="m-mod-row"><m3e-shape name="4-leaf-clover" class="m-mod-shape">${icon('layers')}</m3e-shape><span>${ui.modCursor}</span><em class="alt">${ui.restore}</em></div>
      </div>
    </div>`,
    overlay: `<div class="m-overlay-scene" role="img" aria-label="${alt}">
      <img src="/art/valley.svg" alt="" loading="lazy" width="840" height="510">
      <div class="m-top-pill" aria-hidden="true">${logo()}<span>${ui.hudStats}</span><em>${ui.hudClock}</em></div>
      <div class="island mobile-island" aria-hidden="true">${logo()}<div><b>${ui.islandTitle}</b><small>${ui.islandSub}</small></div>${icon('lock')}</div>
    </div>
    <button type="button" class="button demo" data-mobile-demo hidden>${icon('lock')}${ui.demoBtn}</button>`,
    friends: `<div class="m-card m-friends">
      <div class="m-friends-head">
        <span>${icon('shield')}Root</span>
        <span class="m-privacy">${icon('lock')}${ui.friendMemory}</span>
      </div>
      <div class="segments friend-modes" role="group" aria-label="${ui.modeGroup}" data-friend-mode>
        <button type="button" data-mode-choice="manual" aria-pressed="true">${icon('check')}${ui.modeManual}</button>
        <button type="button" data-mode-choice="auto" aria-pressed="false">${icon('check')}${ui.modeAuto}</button>
      </div>
      <div class="m-friend-shell">
        <m3e-shape class="m-avatar-shape" name="8-leaf-clover" data-friend-shape aria-hidden="true">
          ${icon('users', 'shape-ico-manual')}${icon('checkCircle', 'shape-ico-auto')}
        </m3e-shape>
        <div class="m-friend-body">
          <div class="m-friend-card" data-friend-state="manual">
            <div class="m-friend-info"><b>${ui.friendName}</b><small>${ui.friendHandle}</small></div>
            <div class="m-friend-actions" aria-hidden="true">
              <span class="accept">${ui.friendAccept}</span>
              <span class="decline">${ui.friendDecline}</span>
            </div>
          </div>
          <div class="m-friend-card auto-card" data-friend-state="auto" hidden>
            <div class="m-friend-info"><b>${ui.friendAutoDone}</b><small>${ui.modeAuto}</small></div>
          </div>
        </div>
      </div>
    </div>`,
  };
  return `<div class="art">${art[id]}</div>`;
}

function mobileFeatures(m, home) {
  const badges = {
    launch: ['play', 'slanted'],
    engine: ['tune', '7-sided-cookie'],
    mods: ['puzzle', 'sunny'],
    overlay: ['gamepad', '4-leaf-clover'],
    friends: ['users', '12-sided-cookie'],
  };
  const rows = Object.entries(m.sections).map(([id, [label, title, body, alt]]) => {
    const [glyph, shape] = badges[id];
    return `<article class="feature ${id}" id="m-${id}">
      <div class="feature-copy">
        <div class="eyeline"><m3e-shape name="${shape}">${icon(glyph)}</m3e-shape>${label}</div>
        <h3>${title}</h3>
        <p>${body}</p>
        ${id === 'friends' ? `<a class="text-link guide-link" href="${home}guide/">${icon('book')}${m.guideLink}</a>` : ''}
      </div>
      ${featureArt(id, m.ui, alt)}
    </article>`;
  }).join('');
  return `<section class="features mobile-features wrap" id="mobile-features"><h2 class="section-title">${m.featuresTitle}<svg viewBox="0 0 50 50" aria-hidden="true"><path d="M8 22 12 5M19 29 35 13M26 40 46 37"/></svg></h2>${rows}</section>`;
}

function permissionsMatrix(m, language) {
  const [capCol, basicCol, shizukuCol, rootCol] = m.permissionsColumns;
  const positive = language === 'zh' ? '支持' : 'Yes';
  const cell = val => {
    const yes = val === positive;
    return `<td><span class="perm-pill ${yes ? 'is-yes' : 'is-no'}">${icon(yes ? 'check' : 'windowMinimize')}<span>${val}</span></span></td>`;
  };
  const rows = m.permissionsRows.map(([capability, basic, shizuku, root]) =>
    `<tr><th scope="row">${capability}</th>${cell(basic)}${cell(shizuku)}${cell(root)}</tr>`
  ).join('');
  return `<section class="permissions wrap" id="permissions" aria-labelledby="content">
    <div class="permissions-head">
      <h1 id="content" tabindex="-1">${m.permissionsTitle}</h1>
      <p>${m.permissionsLead}</p>
    </div>
    <div tabindex="0" role="region" aria-labelledby="content" class="table-wrapper">
      <table style="--col-1:'${basicCol}';--col-2:'${shizukuCol}';--col-3:'${rootCol}'">
        <caption class="sr">${m.permissionsTitle}</caption>
        <thead><tr><th scope="col">${capCol}</th><th scope="col">${basicCol}</th><th scope="col">${shizukuCol}</th><th scope="col">${rootCol}</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>
  </section>`;
}

function mobileReleaseBlock(d, kind) {
  const isStable = kind === 'stable';
  const isPreview = kind === 'preview';
  const isDaily = kind === 'daily';
  const titleId = `mobile-${kind}-title`;
  return `<section id="mobile-${kind}-release" class="release-block" aria-labelledby="${titleId}" ${isStable ? '' : 'hidden'}>
    <h2 aria-live="polite" id="${titleId}">${isStable ? d.loading : ''}</h2>
    <p class="release-description"></p>
    ${isPreview ? `<p class="channel-warning" id="mobile-preview-warning">${d.previewWarning}</p>` : ''}
    ${isDaily ? `<p class="channel-warning" id="mobile-daily-warning">${d.dailyWarning}</p>` : ''}
    <div class="actions">
      ${isStable ? `
        <a id="mobile-asset" class="button primary" hidden>${icon('download')}${d.direct}</a>
        <button id="mobile-retry" type="button" class="button primary" hidden>${icon('refresh')}${d.retry}</button>
        <a id="mobile-build-guide" class="button primary" href="${mobileRepo}#本地构建" hidden>${icon('book')}${d.build}</a>` : ''}
      ${isPreview ? `<a id="mobile-preview-asset" class="button primary" aria-describedby="mobile-preview-warning" hidden>${icon('download')}${d.previewDirect}</a>` : ''}
      ${isDaily ? `<a id="mobile-daily-asset" class="button primary" aria-describedby="mobile-daily-warning" hidden>${icon('download')}${d.dailyDirect}</a>` : ''}
      <a class="button tonal proxy-asset" hidden rel="noreferrer noopener" referrerpolicy="no-referrer" aria-describedby="${titleId} mobile-${kind}-proxy-note">${icon('gauge')}${d.proxy}</a>
    </div>
    <p class="proxy-note" id="mobile-${kind}-proxy-note" hidden>${d.proxyNote}</p>
    <div class="hash" hidden><b>SHA-256</b><code></code><button type="button" class="tool" aria-label="${d.copy}" aria-describedby="${titleId}">${icon('copy')}</button><span role="status"></span></div>
    <div class="release-links">
      <a hidden class="text-link release-notes" aria-describedby="${titleId}">${isDaily ? d.actionsRun : d.release}${icon('external')}</a>
      ${extLink(mobileReleases, 'GitHub Releases', 'text-link all-releases')}
    </div>
  </section>`;
}

function mobileDownloadSection(m, language) {
  const d = m.downloads;
  return `<section class="mobile-download-section wrap" id="mobile-download" aria-labelledby="content">
    <div class="download-hero android-download">
      <div class="release">
        <h1 id="content" tabindex="-1">${d.title}</h1>
        <div class="system">${icon('android')}${d.subtitle}</div>
        <div id="mobile-release-panel" data-status="loading">
          ${mobileReleaseBlock(d, 'stable')}
          ${mobileReleaseBlock(d, 'preview')}
          ${mobileReleaseBlock(d, 'daily')}
        </div>
        <noscript><style>#mobile-release-panel{display:none}</style><a class="text-link" href="${mobileReleases}">${d.offline}</a></noscript>
        <div class="download-alt-links">
          <a class="text-link" href="../guide/">${m.permissionsTitle}</a>
          <a class="text-link" href="${desktopHref[language]}">${m.endcapDesktop}</a>
          ${extLink(`${mobileRepo}/actions`, 'GitHub Actions', 'text-link')}
          ${extLink(afdian, m.sponsorLabel, 'text-link')}
        </div>
      </div>
      <div class="install mobile-install">
        <h2>${d.instructions}</h2>
        <ol>${d.steps.map(([title, description]) => `<li><div><h3>${title}</h3><p>${description}</p></div></li>`).join('')}</ol>
        ${extLink(`${mobileRepo}#本地构建`, d.more, 'text-link')}
      </div>
    </div>
  </section>`;
}

function inlineMobileLinks(text, m) {
  const map = {
    discussions: `<a href="${mobileDiscussions}" rel="noopener noreferrer">${m.discussionsLabel}</a>`,
    issues: `<a href="${mobileIssues}" rel="noopener noreferrer">GitHub Issues</a>`,
    pulls: `<a href="${mobilePulls}" rel="noopener noreferrer">Pull Request</a>`,
    afdian: `<a href="${afdian}" rel="noopener noreferrer">${m.afdian}</a>`,
    author: `<a href="${communityGithub}" rel="noopener noreferrer">GitHub (@Flowstrap)</a>`,
    qq: `<a href="${qqGroup}" rel="noopener noreferrer">${m.qqGroup}</a>`,
  };
  return text.replace(/\{(\w+)\}/g, (_, key) => map[key] || '');
}

export function mobilePage(language, page, home) {
  const m = mobileCopy[language];
  const t = language === 'zh' ? zh : en;
  if (page === 'mobile/download') return mobileDownloadSection(m, language);
  if (page === 'mobile/guide') return `${permissionsMatrix(m, language)}
    <section class="faq wrap" id="mobile-faq" aria-labelledby="mobile-questions">
      <div><h2 id="mobile-questions">${m.faq}</h2>${extLink(mobileIssues, m.report, 'text-link')}</div>
      <div class="questions">${m.questions.map(([q, a], i) => `<details ${!i ? 'open' : ''}><summary>${icon('chevronDown')}${q}</summary><p>${a}</p></details>`).join('')}</div>
    </section>`;
  const [titleFirst, ...titleRest] = m.heading.split(' ');
  const titleAccent = titleRest.join(' ');
  return `<section class="hero mobile-hero wrap">
      <div class="intro">
        <div class="hero-eyebrow"><m3e-shape name="soft-burst" aria-hidden="true">${icon('android')}</m3e-shape><span>${m.eyebrow}</span></div>
        <h1 id="content" tabindex="-1">${titleFirst} <span class="title-accent">${titleAccent}<svg aria-hidden="true" viewBox="0 0 232 26" fill="none"><path d="M4 20C28 10 70 11 99 15C144 22 177 18 228 5" stroke="currentColor" stroke-width="8" stroke-linecap="round"/></svg></span></h1>
        <p>${m.intro.map(line => `<span>${line}</span>`).join('')}</p>
        <div class="actions">
          <a class="button primary" href="${home}download/">${icon('android')}${m.cta}</a>
          <a class="button tonal" href="${mobileRepo}">${icon('github')}GitHub</a>
        </div>
        <div class="platform">${m.platform}</div>
      </div>
      ${devicePreview(m, t)}
    </section>
    ${mobileFeatures(m, home)}
    <section class="project-note wrap" aria-labelledby="mobile-note-title">
      <div class="project-note-copy">
        <h2 id="mobile-note-title">${m.projectNoteTitle}</h2>
        <p>${inlineMobileLinks(m.projectNoteBody, m)}</p>
      </div>
      <div class="afdian-embed">
        <iframe src="${afdianLeaflet}" title="${m.afdianEmbedTitle}" width="640" height="200" scrolling="no" loading="lazy" referrerpolicy="strict-origin-when-cross-origin"></iframe>
      </div>
      <div class="actions">
        <a class="button tonal" href="${home}about/#credits">${icon('users')}${t.credits}</a>
        <a class="button primary" href="${afdian}" rel="noopener noreferrer">${icon('afdian')}${m.sponsorLabel}${icon('external')}</a>
        <a class="button tonal" href="${qqGroup}" rel="noopener noreferrer">${icon('qq')}${m.qqGroupLabel}${icon('external')}</a>
        <a class="button tonal" href="${communityGithub}" rel="noopener noreferrer">${icon('github')}${m.authorGithub}${icon('external')}</a>
        ${extLink(mobileDiscussions, m.discussionsLabel, 'button tonal')}
        ${extLink(mobileIssues, m.report, 'button tonal')}
        ${extLink(mobilePulls, m.prLabel, 'button tonal')}
      </div>
    </section>
    <div class="endcap wrap">
      ${logo()}<b>Flowstrap Mobile</b>
      <div class="endcap-actions">
        <a class="button tonal" href="${desktopHref[language]}">${m.endcapDesktop}</a>
        <a class="button primary" href="${home}download/">${icon('android')}${m.endcapCta}</a>
      </div>
    </div>`;
}
