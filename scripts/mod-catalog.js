const builtins = new Map([
  ['selvoxel/corestrap', 'Corestrap'],
  ['purplesstrat/skyboxes', 'Skyboxes'],
  ['gamebanana/roblox', 'GameBanana']
]);
const $ = id => document.getElementById(id);
const label = source => builtins.get(source) || source.replace(/^https:\/\//, '').split('?')[0];
const version = item => {
  if (item.source === 'gamebanana/roblox') {
    const ts = Number(String(item.version || '').replace(/^gb-/, ''));
    return Number.isFinite(ts) && ts > 0 ? new Date(ts * 1000).toLocaleDateString('zh-CN') : item.version;
  }
  return builtins.has(item.source) ? item.version.slice(0, 8) : item.version;
};
const key = item => JSON.stringify([item.source, item.id]);
const message = error => String(error?.message || error);
const size = bytes => !bytes ? 'ZIP' : bytes < 1048576 ? `${Math.ceil(bytes / 1024)} KiB` : `${(bytes / 1048576).toFixed(1)} MiB`;

export function createModCatalog({ getState, call, isTauri, mergeMods, renderMods, markDirty, showSnackbar, escapeHTML: esc, svgIcon, selectSegment }) {
  const settings = () => getState().modCatalog;
  const sources = () => [...builtins.keys(), ...settings().sources];
  const results = new Map();
  const errors = new Map();
  const pending = new Map();
  const items = () => sources().flatMap(source => results.get(source) || []);
  const local = new Map();
  const installed = item => local.get(key(item));
  const canUpdate = item => {
    const current = installed(item)?.community;
    return current && item.update && current.version !== item.version;
  };
  const category = $('catalogCategory');
  const sourceFilter = $('catalogSource');
  const details = $('modDetails');
  const sourceDialog = $('modSources');
  let installing = null;
  let installProgress = null;
  let selected = null;
  let visible = [];
  const batch = 36;
  let limit = batch;

  const sameItem = (a, b) => a && b && a.source === b.source && a.id === b.id;
  function progressText(prog) {
    if (!prog) return '准备下载…';
    if (prog.stage === 'fetching') return '正在获取下载地址…';
    if (prog.stage === 'extracting' || prog.stage === 'installing') return '正在校验并解压安装…';
    if (prog.stage === 'verifying') return '正在校验完整性…';
    const bytes = prog.total
      ? `${size(prog.loaded)} / ${size(prog.total)}`
      : prog.loaded ? size(prog.loaded) : '';
    const pct = Number.isFinite(prog.percent) ? `${prog.percent}%` : '';
    return ['正在下载', bytes, pct].filter(Boolean).join(' · ');
  }
  function progressBarMarkup(prog) {
    const pct = prog?.stage === 'downloading' && Number.isFinite(prog.percent) ? prog.percent : null;
    return `<div class="mod-progress" data-mod-progress="1">
      <div class="mod-progress-head"><span>${esc(progressText(prog))}</span>${pct !== null ? `<strong>${pct}%</strong>` : ''}</div>
      <div class="mod-progress-track${pct === null ? ' is-indeterminate' : ''}"><div class="mod-progress-fill" style="width:${pct ?? 38}%"></div></div>
    </div>`;
  }
  function progress(payload) {
    if (!payload || !installing || !sameItem(installing, payload)) return;
    installProgress = payload;
    const card = $('catalogGrid')?.querySelector('.community-card.is-installing');
    if (card) {
      const box = card.querySelector('[data-mod-progress]');
      if (box) box.outerHTML = progressBarMarkup(installProgress);
      const btn = card.querySelector('[data-install]');
      if (btn) btn.textContent = action(installing);
    }
    const libBtn = $('modsGrid')?.querySelector('[data-updating="1"]');
    if (libBtn) libBtn.textContent = action(installing);
  }

  function changeView(showLibrary) {
    selectSegment('modViews', segment => segment.value === (showLibrary ? 'library' : 'browse'));
    $('modBrowse').hidden = showLibrary;
    $('modLibrary').hidden = !showLibrary;
    document.querySelector('.scroll-area').scrollTop = 0;
  }
  function options(select, title, values, text = value => value) {
    const old = select.value;
    select.replaceChildren(new Option(title, ''), ...values.map(value => new Option(text(value), value)));
    if (values.includes(old)) select.value = old;
  }
  function filters() {
    options(category, '全部分类', [...new Set(items().map(item => item.category))]);
    options(sourceFilter, '全部来源', sources(), label);
  }
  function action(item) {
    if (sameItem(installing, item)) {
      if (installProgress?.stage === 'fetching') return '获取信息…';
      if (installProgress?.stage === 'extracting' || installProgress?.stage === 'installing') return '解压安装中';
      if (Number.isFinite(installProgress?.percent)) return `下载中 ${installProgress.percent}%`;
      return '下载中…';
    }
    if (!installed(item)) return '安装';
    return canUpdate(item) ? '更新' : '已安装';
  }
  function render() {
    local.clear();
    for (const mod of getState().mods) if (mod.community) local.set(key(mod.community), mod);
    const all = items();
    const query = $('catalogSearch').value.trim().toLowerCase();
    visible = all.filter(item => (!category.value || category.value === item.category) &&
      (!sourceFilter.value || sourceFilter.value === item.source) &&
      [item.name, item.author, item.description, item.category, item.source, item.id].some(s => s.toLowerCase().includes(query)));
    const count = all.filter(canUpdate).length;
    $('modUpdatesBtn').hidden = !count;
    $('modUpdatesBtn').textContent = `${count} 个可更新 · 查看已安装`;
    $('modRefreshBtn').disabled = !!pending.size || !!installing || !isTauri;
    $('catalogCount').textContent = `${visible.length} 个资源包${pending.size ? ' · 正在读取清单…' : ''}`;
    $('catalogErrors').hidden = !errors.size;
    $('catalogErrors').textContent = [...errors].map(([id, err]) => `${label(id)}：${err}`).join('；');
    const empty = !isTauri ? '请在 Flowstrap 桌面版中浏览和安装社区资源。' : pending.size ? '正在获取社区资源…' :
      !all.length ? '暂无资源，请检查清单源后重试。' : '没有匹配的资源包，试试其他关键词或筛选条件。';
    $('catalogMore').hidden = visible.length <= limit;
    $('catalogGrid').innerHTML = visible.length ? visible.slice(0, limit).map((item, index) => {
      const icon = ({ '天空盒': 'cloud', '光标': 'cursor', '音效': 'volume' })[item.category];
      const status = action(item);
      const isInstalling = sameItem(installing, item);
      return `<article class="mod-card community-card${isInstalling ? ' is-installing' : ''}">
        <div class="catalog-title"><span class="catalog-icon ico" aria-hidden="true">${svgIcon(typeof icon === 'string' ? icon : 'puzzle')}</span>
          <div class="item-copy"><div class="item-title">${esc(item.name)}</div>
          <div class="item-desc">${esc(item.category)} · ${esc(label(item.source))}</div></div>
        </div>
        <div class="catalog-summary item-desc">${esc(item.description || item.author || item.id)}</div>
        ${isInstalling ? progressBarMarkup(installProgress) : ''}
        <div class="catalog-actions"><span>${size(item.size)}</span>
          <m3e-button variant="text" data-details="${index}">详情</m3e-button>
          <m3e-button variant="${canUpdate(item) ? 'filled' : 'tonal'}" data-install="${index}" ${installing || status === '已安装' ? 'disabled' : ''}>${status}</m3e-button>
        </div>
      </article>`;
    }).join('') : `<div class="empty-block">${empty}</div>`;
  }
  function libraryRow(mod) {
    const r = mod.community;
    if (!r) return '';
    const item = results.get(r.source)?.find(m => m.id === r.id);
    const isUpdatingThis = item && sameItem(installing, item);
    return `<div class="catalog-actions"><span>${esc(label(r.source))} · ${esc(version(r))}</span>
      ${item && canUpdate(item) ? `<m3e-button variant="filled" data-update="${esc(mod.id)}" ${isUpdatingThis ? 'data-updating="1"' : ''} ${installing ? 'disabled' : ''}>${action(item)}</m3e-button>` : ''}</div>`;
  }
  function showDetails(item) {
    selected = item;
    $('modDetailTitle').textContent = item.name;
    $('modDescription').textContent = item.description || '暂无描述';
    const current = installed(item)?.community;
    const downloadMode = item.source === 'gamebanana/roblox'
      ? 'GameBanana · ZIP + MD5 校验'
      : builtins.has(item.source)
        ? `${size(item.size)} · Git 文件校验`
        : 'ZIP · SHA-256 校验';
    const facts = [['分类', item.category], ['作者', item.author || '未注明'], ['来源', label(item.source)],
      ['版本', version(item)], ['下载', downloadMode]];
    if (item.payload?.paths) facts.push(['覆盖路径', item.payload.paths.join('\n')]);
    if (item.payload?.profileUrl) facts.push(['GameBanana 页面', item.payload.profileUrl]);
    if (item.payload?.host && !item.payload?.profileUrl) facts.push(['下载域名', item.payload.host], ['SHA-256', item.payload.sha256]);
    if (current) facts.push(['本地版本', version(current)]);
    $('modFacts').innerHTML = facts.map(([k,v]) => `<dt>${k}</dt><dd>${esc(v)}</dd>`).join('');
    $('modDetailAction').textContent = action(item);
    $('modDetailAction').disabled = !!installing || (!!current && !canUpdate(item));
    details.showModal();
  }
  async function install(item) {
    if (!item || installing || (installed(item) && !canUpdate(item))) return;
    const updating = !!installed(item);
    const {source, id, version} = item;
    installing = item;
    installProgress = { source, id, stage: 'downloading', loaded: 0, total: item.size || null, percent: item.size ? 0 : null };
    details.close();
    renderMods();
    try {
      const mods = await call('install_community_mod', {source, id, version});
      mergeMods(mods);
      showSnackbar(updating ? `${item.name} 已更新，保留原启用状态` : `${item.name} 已安装，请在「已安装」中启用并保存`);
    } catch (error) {
      showSnackbar(message(error), 'alert');
    } finally {
      installing = null;
      installProgress = null;
      renderMods();
    }
  }
  function load(source) {
    if (pending.has(source)) return pending.get(source);
    const task = call('fetch_mod_catalog', {source}).then(list => {
      if (!sources().includes(source)) return;
      results.set(source, list);
      errors.delete(source);
    }).catch(error => {
      if (!sources().includes(source)) return;
      errors.set(source, message(error));
      results.delete(source);
    }).finally(() => {
      pending.delete(source);
      filters();
      renderMods();
    });
    pending.set(source, task);
    return task;
  }
  async function refresh(list, silent = false) {
    if (!isTauri || !getState().desktopReady || !list.length) return;
    const tasks = list.map(load);
    render();
    await Promise.all(tasks);
    const count = items().filter(canUpdate).length;
    if (count && (!silent || getState().activePage !== 'mods')) showSnackbar(`有 ${count} 个社区资源可更新，请查看 Mods`);
    else if (!silent) showSnackbar(errors.size ? '部分清单读取失败，请查看来源提示' : '清单已刷新，未发现可用更新', errors.size ? 'alert' : 'checkCircle');
  }
  function enter() {
    void refresh(sources().filter(id => !results.has(id) && !pending.has(id)), true);
  }
  function startup() {
    if (!settings().autoCheck) return;
    const used = new Set(getState().mods.map(m => m.community?.source));
    void refresh(sources().filter(id => used.has(id)), true);
  }
  function sync() {
    for (const map of [results, errors]) for (const id of map.keys()) if (!sources().includes(id)) map.delete(id);
    $('modAutoCheck').checked = settings().autoCheck;
    filters();
    renderSources();
  }
  function renderSources() {
    $('modSourceList').innerHTML = sources().map(source => `<div class="catalog-actions">
      <span>${esc(source)}</span>${builtins.has(source) ? '<small>内置</small>' :
      `<m3e-button variant="text" data-remove-source="${esc(source)}">移除</m3e-button>`}</div>`).join('');
  }
  $('modSourcesBtn').onclick = () => sourceDialog.showModal();
  $('modAutoCheck').onchange = e => {
    settings().autoCheck = e.target.checked;
    markDirty();
  };
  $('modSourceList').onclick = e => {
    const source = e.target.closest('[data-remove-source]')?.dataset.removeSource;
    if (!source) return;
    settings().sources = settings().sources.filter(id => id !== source);
    markDirty();
    sync();
    renderMods();
    $('modSourceHint').textContent = '已移除来源，已安装的文件不受影响。请保存配置。';
  };
  $('modSourceForm').onsubmit = async e => {
    e.preventDefault();
    const input = $('modSourceUrl');
    const hint = $('modSourceHint');
    if (!isTauri) return void (hint.textContent = '请在桌面版中添加清单。');
    if ($('modSourceAdd').disabled) return;
    try {
      const url = new URL(input.value.trim());
      if (url.protocol !== 'https:' || url.username || url.password || url.port || url.hash) throw Error('请使用不含凭据、片段或端口的 HTTPS 地址。');
      const source = url.href;
      const prefs = settings();
      if (prefs.sources.includes(source)) throw Error('该清单源已存在。');
      if (prefs.sources.length >= 8) throw Error('最多可添加 8 个清单源。');
      $('modSourceAdd').disabled = true;
      hint.textContent = '正在验证清单…';
      const list = await call('fetch_mod_catalog', {source});
      if (prefs !== settings()) return;
      prefs.sources.push(source);
      results.set(source, list);
      input.value = '';
      markDirty();
      sync();
      renderMods();
      hint.textContent = `已添加 ${list.length} 个资源包，请保存配置。`;
    } catch (error) {
      hint.textContent = message(error);
    } finally {
      $('modSourceAdd').disabled = false;
    }
  };
  $('modRefreshBtn').onclick = () => void refresh(sources());
  $('modUpdatesBtn').onclick = () => changeView(true);
  $('modViews').querySelectorAll('m3e-button-segment').forEach(button => {
    button.addEventListener('change', () => { if (button.checked) changeView(button.value === 'library'); });
  });
  function filterChanged() { limit = batch; render(); }
  $('catalogMore').onclick = () => { limit += batch; render(); };
  $('catalogSearch').oninput = category.onchange = sourceFilter.onchange = filterChanged;
  $('catalogSearchBar').addEventListener('clear', () => { $('catalogSearch').value = ''; filterChanged(); });
  $('catalogGrid').onclick = e => {
    const btn = e.target.closest('m3e-button');
    if (!btn || btn.disabled) return;
    if (btn.hasAttribute('data-details')) showDetails(visible[btn.dataset.details]);
    else void install(visible[btn.dataset.install]);
  };
  $('modDetailAction').onclick = () => void install(selected);
  $('modsGrid').onclick = e => {
    const id = e.target.closest('[data-update]')?.dataset.update;
    const r = id && getState().mods.find(m => m.id === id)?.community;
    if (r) void install(results.get(r.source)?.find(item => item.id === r.id));
  };
  return { sync, render, libraryRow, enter, startup, progress };
}
