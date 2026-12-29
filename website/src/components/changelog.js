import { mobileHistory, mobileCopy } from '../locales/mobile.js';
import { mobileRepo } from './mobile.js';
import { history } from '../locales/changelog.js';
import { icon } from './icons.js';

const labels = {
  zh: {
    title: '更新日志', index: '版本索引', daily: '每日构建', alpha: '公开测试版', stable: '正式版',
    release: '发布记录', build: '构建记录', light: '浅色长图', dark: '深色长图',
    note: '每日构建的条目汇总上一版本以来的变更。其余版本的日期以 GitHub 发布记录（UTC）为准。',
  },
  en: {
    title: 'Changelog', index: 'Versions', daily: 'Daily build', alpha: 'Public alpha', stable: 'Stable release',
    release: 'Release', build: 'Build', light: 'Light poster (ZH)', dark: 'Dark poster (ZH)',
    note: 'Daily entries cover changes since the preceding version. Release dates follow GitHub records in UTC.',
  },
};
const shapes = {daily: '12-sided-cookie', alpha: '4-leaf-clover', stable: '8-leaf-clover'};
const channel = ({run,version}) => run ? 'daily' : version.includes('-') ? 'alpha' : 'stable';
const anchor = ({run,version}) => run ? `daily-${version.split('#')[1]}` : `v${version}`;
const badge = (key, glyph) => `<m3e-shape aria-hidden="true" name="${shapes[key]}">${glyph ? icon(glyph) : ''}</m3e-shape>`;
const text = value => value.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');

// Same stagger and five tonal steps as the release kit. The title stays live text.
function masthead(t, product = 'Flowstrap') {
  const tiles = Array.from({length: 40}, (_, i) => {
    const row = Math.floor(i / 10), col = i % 10, step = (row * 7 + col * 13 + 1) % 5;
    const color = Math.max(0, Math.round(col * 3.2 / 9) + (step === 0 ? -1 : step === 4 ? 1 : 0));
    return `<rect x="${148*col - (row%2 ? 67 : 0)}" y="${148*row}" width="138" height="138" rx="${(row+col+1)%3 ? 34 : 69}" fill="var(--tile-${color})"/>`;
  });
  return `<div class="log-mast">
    <div class="log-ribbon" aria-hidden="true">${'<span>更新日志 &nbsp; CHANGELOG</span>'.repeat(4)}</div>
    <div class="log-field">
      <svg viewBox="0 0 1280 582" aria-hidden="true" preserveAspectRatio="xMidYMid slice">${tiles.join('')}</svg>
      <h1 id="content" tabindex="-1">${product} <span>${t.title}</span></h1>
      <span class="log-mark" aria-hidden="true"></span>
    </div>
  </div>`;
}

function sectionContent(section, language, compact) {
  const [title,...sentences] = section[language];
  const channels = section.art === 'channels' ? `<ul class="log-channels">${['Daily','Alpha','Stable'].map(name =>
    `<li data-channel="${name.toLowerCase()}">${badge(name.toLowerCase())}${name}</li>`).join('')}</ul>` : '';
  const body = text(sentences.join(language === 'zh' ? '' : ' '))
    .replaceAll('Alt + J', 'Alt&nbsp;+&nbsp;J').replaceAll('HTTP 500', 'HTTP&nbsp;500');
  return `<div class="log-section${section.art ? ` log-${section.art}` : ''}">
      ${compact ? '' : `<div class="log-subhead"><h3>${text(title)}</h3>${channels}</div>`}
      <p>${body}</p>
    </div>`;
}

function entry(row, language, t, dateFormat) {
  const {version, date, run, sections} = row;
  const key = channel(row), compact = sections.length === 1;
  const source = run ? `actions/runs/${run}` : `releases/tag/v${version}`;
  const label = compact ? sections[0][language][0] : t[key];
  return `<article class="log-entry${compact ? ' log-compact' : ''}" data-channel="${key}" id="${anchor(row)}">
    <div class="log-heading">
      ${badge(key,row.icon)}
      <h2>${text(version)} <span>${text(label)}</span></h2>
      <div class="log-meta"><time datetime="${date}">${dateFormat.format(new Date(date))}</time>
        <a class="log-source" href="https://github.com/Flowstrap/Flowstrap/${source}">${run ? t.build : t.release}<span class="sr"> ${text(version)}</span>${icon('external')}</a>
      </div>
    </div>
    ${sections.map(section=>sectionContent(section,language,compact)).join('')}
  </article>`;
}

export function changelogPage(language) {
  const t = labels[language];
  const latest = history.find(row => !row.run);
  const dates = new Intl.DateTimeFormat(language === 'zh' ? 'zh-CN' : 'en-US', {dateStyle:'long', timeZone:'UTC'});
  return `<div class="changelog wrap">
    ${masthead(t)}
    <div class="log-layout">
      <nav class="log-index" aria-labelledby="versions">
        <h2 id="versions">${t.index}</h2>
        <ol>${history.map(row=>`<li data-channel="${channel(row)}"><a href="#${anchor(row)}">${badge(channel(row))}${text(row.version)}</a></li>`).join('')}</ol>
        <div class="log-posters">${['light','dark'].map(mode=>`<a href="https://github.com/Flowstrap/Flowstrap/releases/download/v${latest.version}/flowstrap-update-${mode}.png" download>${icon('download')}${t[mode]}</a>`).join('')}</div>
      </nav>
      <div class="log-feed">
        <div class="log-new" data-since="${latest.date}" hidden>
          ${language === 'zh' ? '新版本已发布，查看发布说明' : 'New releases on GitHub'}
        </div>
        ${history.map(row=>entry(row,language,t,dates)).join('')}
        <p class="log-note">${t.note}</p>
      </div>
    </div>
  </div>`;
}

function mobileEntry(row, language, t, dateFormat) {
  if (row.version) {
    const key = channel(row);
    const compact = row.sections.length === 1;
    const label = compact ? row.sections[0][language][0] : t[key];
    return `<article class="log-entry${compact ? ' log-compact' : ''}" data-channel="${key}" id="${anchor(row)}">
      <div class="log-heading">
        ${badge(key, row.icon)}
        <h2>${text(row.version)} <span>${text(label)}</span></h2>
        <div class="log-meta"><time datetime="${row.date}">${dateFormat.format(new Date(row.date))}</time>
          <a class="log-source" href="${mobileRepo}/releases/tag/v${row.version}">${t.release}<span class="sr"> ${text(row.version)}</span>${icon('external')}</a>
        </div>
      </div>
      ${row.sections.map(section => sectionContent(section, language, compact)).join('')}
    </article>`;
  }
  return `<article class="log-entry log-compact" data-channel="daily" id="${row.id}">
    <div class="log-heading"><h2>${text(row[language][0])}</h2>
      <div class="log-meta"><time datetime="${row.date}">${dateFormat.format(new Date(row.date))}</time>
        <a class="log-source" href="${mobileRepo}/commit/${row.commit}">${row.commit.slice(0, 7)}${icon('external')}</a>
      </div>
    </div>
    <div class="log-section"><p>${text(row[language][1])}</p></div>
  </article>`;
}

export function mobileChangelog(language) {
  const t = labels[language];
  const zh = language === 'zh';
  const latest = mobileHistory.find(row => row.version);
  const dates = new Intl.DateTimeFormat(zh ? 'zh-CN' : 'en-US', { dateStyle: 'long', timeZone: 'UTC' });
  const navItem = row => {
    if (row.version) {
      const key = channel(row);
      return `<li data-channel="${key}"><a href="#${anchor(row)}">${badge(key)}${text(row.version)}</a></li>`;
    }
    return `<li data-channel="daily"><a href="#${row.id}">${badge('daily')}${text(row[language][0])}</a></li>`;
  };
  return `<div class="changelog wrap">
    ${masthead(t, 'Flowstrap Mobile')}
    <div class="log-layout">
      <nav class="log-index" aria-labelledby="changes">
        <h2 id="changes">${zh ? '版本与记录' : 'Releases'}</h2>
        <ol>${mobileHistory.map(navItem).join('')}</ol>
        ${latest ? `<div class="log-posters">${['light', 'dark'].map(mode => `<a href="${mobileRepo}/releases/download/v${latest.version}/flowstrap-update-${mode}.png" download>${icon('download')}${t[mode]}</a>`).join('')}</div>` : ''}
      </nav>
      <div class="log-feed">
        <p class="log-note">${mobileCopy[language].logNote}</p>
        ${mobileHistory.map(row => mobileEntry(row, language, t, dates)).join('')}
      </div>
    </div>
  </div>`;
}
