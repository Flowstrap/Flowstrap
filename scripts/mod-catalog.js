const builtins = new Map([
  ['gamebanana/roblox', 'GameBanana'],
  ['selvoxel/corestrap', 'Corestrap'],
  ['purplesstrat/skyboxes', 'Skyboxes']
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
const thumbKey = (source, id, previewId) => JSON.stringify([source, id, previewId]);
const message = error => String(error?.message || error);
const size = bytes => !bytes ? 'ZIP' : bytes < 1048576 ? `${Math.ceil(bytes / 1024)} KiB` : `${(bytes / 1048576).toFixed(1)} MiB`;
const validImageDataUrl = src => typeof src === 'string' && /^data:image\/(png|jpeg|webp|gif);base64,[A-Za-z0-9+/=]+$/.test(src);
const categoryIcon = cat => ({
  '天空盒': 'cloud',
  '光标': 'cursor',
  '音效': 'volume',
  '字体': 'code',
  '材质': 'palette',
  '界面': 'dashboard'
})[cat] || 'puzzle';
const isPixelHint = (item, preview) =>
  item?.category === '光标' ||
  (Number(preview?.width) > 0 && Number(preview?.width) <= 96 && Number(preview?.height) > 0 && Number(preview?.height) <= 96);
const isPixelImg = (item, img) =>
  item?.category === '光标' ||
  (img?.naturalWidth > 0 && img?.naturalHeight > 0 && img.naturalWidth <= 96 && img.naturalHeight <= 96);
const MAX_THUMB_CACHE = 240;
const MAX_THUMB_CONCURRENCY = 4;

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

  const thumbCache = new Map();
  const thumbPending = new Map();
  const thumbFailed = new Set();
  const thumbQueue = [];
  let activeThumbLoads = 0;
  let observer = null;

  let installing = null;
  let installProgress = null;
  let selected = null;
  let detailSeq = 0;
  let detailImageSeq = 0;
  let detailPreviews = [];
  let detailIndex = 0;
  let detailExtraFacts = [];
  let visible = [];
  const batch = 36;
  let limit = batch;

  const sameItem = (a, b) => a && b && a.source === b.source && a.id === b.id;

  function cacheThumb(tKey, dataUrl) {
    if (thumbCache.has(tKey)) thumbCache.delete(tKey);
    thumbCache.set(tKey, dataUrl);
    while (thumbCache.size > MAX_THUMB_CACHE) {
      const oldest = thumbCache.keys().next().value;
      thumbCache.delete(oldest);
    }
  }

  function clearFailedForSource(source) {
    for (const k of thumbFailed) {
      try {
        const [src] = JSON.parse(k);
        if (src === source) thumbFailed.delete(k);
      } catch {
        thumbFailed.delete(k);
      }
    }
  }

  function findItem(source, id) {
    return results.get(source)?.find(entry => entry.id === id) || null;
  }

  function itemPreviews(item) {
    if (!item) return [];
    if (Array.isArray(item.previews) && item.previews.length) return item.previews;
    if (item.thumbnail) return [item.thumbnail];
    return [];
  }

  function applyCardThumb(button, src) {
    const item = findItem(button.dataset.thumbSource, button.dataset.thumbId);
    const pixel = isPixelHint(item, item?.thumbnail);
    const img = document.createElement('img');
    img.alt = '';
    img.decoding = 'async';
    img.src = src;
    if (pixel) {
      img.classList.add('is-pixel');
      button.classList.add('is-pixel');
    }
    img.addEventListener('load', () => {
      if (isPixelImg(item, img)) {
        img.classList.add('is-pixel');
        button.classList.add('is-pixel');
      }
    }, { once: true });
    const oldContent = button.querySelector('.catalog-thumb-skeleton, .catalog-thumb-fallback, img');
    if (oldContent) oldContent.replaceWith(img);
    else button.prepend(img);
  }

  function applyCardFallback(button) {
    const item = findItem(button.dataset.thumbSource, button.dataset.thumbId);
    const iconName = categoryIcon(item?.category);
    const fallback = document.createElement('div');
    fallback.className = 'catalog-thumb-fallback';
    fallback.innerHTML = `<span class="ico" aria-hidden="true">${svgIcon(iconName)}</span>`;
    const oldContent = button.querySelector('.catalog-thumb-skeleton, .catalog-thumb-fallback, img');
    if (oldContent) oldContent.replaceWith(fallback);
    else button.prepend(fallback);
  }

  function updateCardsForThumb(source, id, previewId, src, failed = false) {
    const grid = $('catalogGrid');
    if (!grid) return;
    grid.querySelectorAll('.catalog-thumb[data-thumb-preview]').forEach(button => {
      if (button.dataset.thumbSource === source &&
        button.dataset.thumbId === id &&
        button.dataset.thumbPreview === previewId) {
        if (failed) applyCardFallback(button);
        else applyCardThumb(button, src);
      }
    });
  }

  function drainThumbQueue() {
    while (activeThumbLoads < MAX_THUMB_CONCURRENCY && thumbQueue.length) {
      const task = thumbQueue.shift();
      const tKey = thumbKey(task.source, task.id, task.previewId);
      if (thumbCache.has(tKey) || thumbFailed.has(tKey)) {
        task.resolve(thumbCache.get(tKey) || null);
        continue;
      }
      activeThumbLoads++;
      call('fetch_mod_thumbnail', {
        source: task.source,
        id: task.id,
        previewId: task.previewId
      }).then(dataUrl => {
        if (!validImageDataUrl(dataUrl)) throw new Error('无效的预览图数据');
        cacheThumb(tKey, dataUrl);
        thumbFailed.delete(tKey);
        updateCardsForThumb(task.source, task.id, task.previewId, dataUrl, false);
        updateFilmstripThumb(task.source, task.id, task.previewId, dataUrl);
        task.resolve(dataUrl);
      }).catch(() => {
        thumbFailed.add(tKey);
        updateCardsForThumb(task.source, task.id, task.previewId, '', true);
        task.resolve(null);
      }).finally(() => {
        thumbPending.delete(tKey);
        activeThumbLoads--;
        drainThumbQueue();
      });
    }
  }

  function fetchThumbnail(source, id, previewId, { priority = false, force = false } = {}) {
    if (!isTauri || !source || !id || !previewId) return Promise.resolve(null);
    const tKey = thumbKey(source, id, previewId);
    if (force) thumbFailed.delete(tKey);
    if (thumbCache.has(tKey)) return Promise.resolve(thumbCache.get(tKey));
    if (thumbFailed.has(tKey)) return Promise.resolve(null);
    if (thumbPending.has(tKey)) return thumbPending.get(tKey);
    const promise = new Promise(resolve => {
      const entry = { source, id, previewId, resolve };
      if (priority) thumbQueue.unshift(entry);
      else thumbQueue.push(entry);
      drainThumbQueue();
    });
    thumbPending.set(tKey, promise);
    return promise;
  }

  function ensureObserver() {
    if (observer || typeof IntersectionObserver !== 'function') return observer;
    const scrollArea = document.querySelector('.scroll-area');
    observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const btn = entry.target;
        observer.unobserve(btn);
        const { thumbSource, thumbId, thumbPreview } = btn.dataset;
        if (!thumbSource || !thumbId || !thumbPreview) continue;
        void fetchThumbnail(thumbSource, thumbId, thumbPreview);
      }
    }, { root: scrollArea || null, rootMargin: '240px 0px' });
    return observer;
  }

  function observeThumbs() {
    const grid = $('catalogGrid');
    if (!grid || !isTauri) return;
    const io = ensureObserver();
    if (io) io.disconnect();
    grid.querySelectorAll('.catalog-thumb[data-thumb-preview]').forEach(btn => {
      const tKey = thumbKey(btn.dataset.thumbSource, btn.dataset.thumbId, btn.dataset.thumbPreview);
      if (thumbCache.has(tKey) || thumbFailed.has(tKey)) return;
      if (io) io.observe(btn);
      else void fetchThumbnail(btn.dataset.thumbSource, btn.dataset.thumbId, btn.dataset.thumbPreview);
    });
  }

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
  const ALL_FILTER = '__all__';
  const filterValue = select => !select || select.value === ALL_FILTER ? '' : select.value;
  function makeOption(text, value, selected = false) {
    const opt = document.createElement('m3e-option');
    opt.value = value;
    opt.textContent = text;
    if (selected) {
      opt.selected = true;
      opt.setAttribute('selected', '');
    }
    return opt;
  }
  function options(select, title, values, text = value => value) {
    const current = filterValue(select);
    const old = values.includes(current) ? current : ALL_FILTER;
    const arrow = select.querySelector('[slot="arrow"]');
    const list = [
      makeOption(title, ALL_FILTER, old === ALL_FILTER),
      ...values.map(value => makeOption(text(value), value, value === old))
    ];
    select.replaceChildren(...(arrow ? [arrow, ...list] : list));
    select.value = old;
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
  function renderCardThumb(item, index) {
    const iconName = categoryIcon(item.category);
    const previews = itemPreviews(item);
    const thumb = item.thumbnail;
    if (!thumb || !thumb.id) {
      return `<button type="button" class="catalog-thumb is-emblem" data-details="${index}" aria-label="查看 ${esc(item.name)} 的详情">
        <span class="catalog-emblem-icon ico" aria-hidden="true">${svgIcon(iconName)}</span>
      </button>`;
    }
    const tKey = thumbKey(item.source, item.id, thumb.id);
    const cached = thumbCache.get(tKey);
    const failed = thumbFailed.has(tKey);
    const pixel = isPixelHint(item, thumb);
    const inner = cached
      ? `<img src="${cached}" alt="" decoding="async"${pixel ? ' class="is-pixel"' : ''} />`
      : failed
        ? `<div class="catalog-thumb-fallback"><span class="ico" aria-hidden="true">${svgIcon(iconName)}</span></div>`
        : `<div class="catalog-thumb-skeleton"><span class="ico" aria-hidden="true">${svgIcon(iconName)}</span></div>`;
    const badge = previews.length > 1
      ? `<span class="catalog-thumb-badge"><span class="ico sm" aria-hidden="true">${svgIcon('image')}</span>${previews.length} 张预览</span>`
      : '';
    return `<button type="button" class="catalog-thumb${pixel ? ' is-pixel' : ''}" data-details="${index}" data-thumb-source="${esc(item.source)}" data-thumb-id="${esc(item.id)}" data-thumb-preview="${esc(thumb.id)}" aria-label="查看 ${esc(item.name)} 的预览与详情">${inner}${badge}</button>`;
  }
  function render() {
    local.clear();
    for (const mod of getState().mods) if (mod.community) local.set(key(mod.community), mod);
    const all = items();
    const query = $('catalogSearch').value.trim().toLowerCase();
    const selectedCategory = filterValue(category);
    const selectedSource = filterValue(sourceFilter);
    visible = all.filter(item => (!selectedCategory || selectedCategory === item.category) &&
      (!selectedSource || selectedSource === item.source) &&
      [item.name, item.author, item.description, item.category, item.source, item.id].some(s => String(s || '').toLowerCase().includes(query)));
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
      const status = action(item);
      const isInstalling = sameItem(installing, item);
      const meta = [item.category, label(item.source), item.likes > 0 ? `${item.likes} 赞` : ''].filter(Boolean).join(' · ');
      return `<article class="mod-card community-card${isInstalling ? ' is-installing' : ''}">
        ${renderCardThumb(item, index)}
        <div class="catalog-title">
          <div class="item-copy"><div class="item-title">${esc(item.name)}</div>
          <div class="item-desc">${esc(meta)}</div></div>
        </div>
        <div class="catalog-summary item-desc">${esc(item.description || item.author || item.id)}</div>
        ${isInstalling ? progressBarMarkup(installProgress) : ''}
        <div class="catalog-actions"><span>${size(item.size)}</span>
          <m3e-button variant="text" data-details="${index}">详情</m3e-button>
          <m3e-button variant="${canUpdate(item) ? 'filled' : 'tonal'}" data-install="${index}" ${installing || status === '已安装' ? 'disabled' : ''}>${status}</m3e-button>
        </div>
      </article>`;
    }).join('') : `<div class="empty-block">${empty}</div>`;
    if (visible.length) {
      $('catalogGrid').querySelectorAll('.catalog-thumb img').forEach(img => {
        const button = img.closest('.catalog-thumb');
        const item = button && findItem(button.dataset.thumbSource, button.dataset.thumbId);
        if (img.complete && isPixelImg(item, img)) {
          img.classList.add('is-pixel');
          button.classList.add('is-pixel');
        } else {
          img.addEventListener('load', () => {
            if (isPixelImg(item, img)) {
              img.classList.add('is-pixel');
              button.classList.add('is-pixel');
            }
          }, { once: true });
        }
      });
      observeThumbs();
    }
  }
  function libraryRow(mod) {
    const r = mod.community;
    if (!r) return '';
    const item = results.get(r.source)?.find(m => m.id === r.id);
    const isUpdatingThis = item && sameItem(installing, item);
    return `<div class="catalog-actions"><span>${esc(label(r.source))} · ${esc(version(r))}</span>
      ${item && canUpdate(item) ? `<m3e-button variant="filled" data-update="${esc(mod.id)}" ${isUpdatingThis ? 'data-updating="1"' : ''} ${installing ? 'disabled' : ''}>${action(item)}</m3e-button>` : ''}</div>`;
  }

  function renderDetailFacts() {
    if (!selected) return;
    const item = selected;
    const current = installed(item)?.community;
    const downloadMode = item.source === 'gamebanana/roblox'
      ? 'GameBanana · ZIP + MD5 校验'
      : builtins.has(item.source)
        ? `${size(item.size)} · Git 文件校验`
        : 'ZIP · SHA-256 校验';
    const facts = [['分类', item.category], ['作者', item.author || '未注明'], ['来源', label(item.source)],
      ['版本', version(item)], ['下载', downloadMode]];
    if (item.size > 0 && item.source === 'gamebanana/roblox') facts.push(['压缩包大小', size(item.size)]);
    if (item.likes > 0 || item.views > 0) {
      const stats = [item.views > 0 ? `${item.views} 次浏览` : '', item.likes > 0 ? `${item.likes} 赞` : ''].filter(Boolean).join(' · ');
      if (stats) facts.push(['热度', stats]);
    }
    for (const pair of detailExtraFacts) facts.push(pair);
    if (item.payload?.paths) facts.push(['覆盖路径', item.payload.paths.join('\n')]);
    if (item.payload?.profileUrl) facts.push(['GameBanana 页面', item.payload.profileUrl]);
    if (item.payload?.host && !item.payload?.profileUrl) facts.push(['下载域名', item.payload.host], ['SHA-256', item.payload.sha256]);
    if (current) facts.push(['本地版本', version(current)]);
    $('modFacts').innerHTML = facts.map(([k, v]) => `<dt>${esc(k)}</dt><dd>${esc(v)}</dd>`).join('');
  }

  function updateFilmstripThumb(source, id, previewId, dataUrl) {
    if (!details.open || !selected || selected.source !== source || selected.id !== id) return;
    const strip = $('modPreviewStrip');
    if (!strip) return;
    strip.querySelectorAll('button[data-preview-id]').forEach(btn => {
      if (btn.dataset.previewId !== previewId) return;
      const pixel = isPixelHint(selected, detailPreviews[Number(btn.dataset.previewIndex)]);
      const img = document.createElement('img');
      img.alt = '';
      img.decoding = 'async';
      img.src = dataUrl;
      if (pixel) img.classList.add('is-pixel');
      img.addEventListener('load', () => {
        if (isPixelImg(selected, img)) img.classList.add('is-pixel');
      }, { once: true });
      btn.replaceChildren(img);
    });
  }

  function showDetailImage(force = false) {
    const stage = $('modPreviewStage');
    const img = $('modPreviewImg');
    const placeholder = $('modPreviewPlaceholder');
    const statusEl = $('modPreviewStatus');
    const retryBtn = $('modPreviewRetry');
    const prevBtn = $('modPreviewPrev');
    const nextBtn = $('modPreviewNext');
    const meta = $('modPreviewMeta');
    const captionEl = $('modPreviewCaption');
    const counterEl = $('modPreviewCounter');
    const strip = $('modPreviewStrip');

    if (!selected || !detailPreviews.length) {
      stage.hidden = true;
      img.hidden = true;
      img.removeAttribute('src');
      return;
    }

    stage.hidden = false;
    detailIndex = ((detailIndex % detailPreviews.length) + detailPreviews.length) % detailPreviews.length;
    const preview = detailPreviews[detailIndex];
    const multi = detailPreviews.length > 1;
    prevBtn.hidden = !multi;
    nextBtn.hidden = !multi;

    const caption = String(preview.caption || '').trim();
    captionEl.textContent = caption;
    counterEl.textContent = multi ? `${detailIndex + 1} / ${detailPreviews.length}` : '';
    meta.hidden = !caption && !multi;

    strip.hidden = !multi;
    if (multi) {
      strip.innerHTML = detailPreviews.map((p, idx) => {
        const tKey = thumbKey(selected.source, selected.id, p.id);
        const cached = thumbCache.get(tKey);
        const pixel = isPixelHint(selected, p);
        const content = cached
          ? `<img src="${cached}" alt="" decoding="async"${pixel ? ' class="is-pixel"' : ''} />`
          : `<span class="ico sm" aria-hidden="true">${svgIcon('image')}</span>`;
        return `<button type="button" class="mod-preview-thumb${idx === detailIndex ? ' is-active' : ''}" data-preview-index="${idx}" data-preview-id="${esc(p.id)}" aria-label="查看第 ${idx + 1} 张预览" aria-pressed="${idx === detailIndex ? 'true' : 'false'}">${content}</button>`;
      }).join('');
      for (const p of detailPreviews) {
        if (p.id !== preview.id) void fetchThumbnail(selected.source, selected.id, p.id);
      }
    } else {
      strip.innerHTML = '';
    }

    const reqSeq = ++detailImageSeq;
    const tKey = thumbKey(selected.source, selected.id, preview.id);
    const cached = !force ? thumbCache.get(tKey) : null;
    const applyMainImage = src => {
      img.classList.toggle('is-pixel', isPixelHint(selected, preview));
      img.alt = caption || `${selected.name} 预览 ${detailIndex + 1}`;
      img.onload = () => {
        img.classList.toggle('is-pixel', isPixelImg(selected, img));
      };
      img.src = src;
      img.hidden = false;
      placeholder.hidden = true;
    };

    if (cached) {
      applyMainImage(cached);
      return;
    }

    img.hidden = true;
    placeholder.hidden = false;
    retryBtn.hidden = true;
    statusEl.textContent = '正在加载预览…';
    const currentItem = selected;
    fetchThumbnail(currentItem.source, currentItem.id, preview.id, { priority: true, force }).then(src => {
      if (reqSeq !== detailImageSeq || !details.open) return;
      if (src) {
        applyMainImage(src);
      } else {
        img.hidden = true;
        placeholder.hidden = false;
        statusEl.textContent = '预览加载失败';
        retryBtn.hidden = false;
      }
    });
  }

  function showDetails(item) {
    if (!item) return;
    selected = item;
    const seq = ++detailSeq;
    detailPreviews = itemPreviews(item).slice();
    detailIndex = 0;
    detailExtraFacts = [];

    $('modDetailTitle').textContent = item.name;
    $('modDescription').textContent = item.description || '暂无描述';
    renderDetailFacts();
    showDetailImage();

    const current = installed(item)?.community;
    $('modDetailAction').textContent = action(item);
    $('modDetailAction').disabled = !!installing || (!!current && !canUpdate(item));
    details.showModal();

    if (isTauri && item.source === 'gamebanana/roblox') {
      call('fetch_mod_details', { source: item.source, id: item.id }).then(info => {
        if (seq !== detailSeq || !details.open || !info) return;
        if (typeof info.description === 'string' && info.description.trim()) {
          item.description = info.description.trim();
          $('modDescription').textContent = item.description;
        }
        if (Number(info.size) > 0) item.size = Number(info.size);
        const extra = [];
        if (typeof info.fileName === 'string' && info.fileName.trim()) extra.push(['文件名', info.fileName.trim()]);
        if (Number(info.downloadCount) > 0) extra.push(['下载次数', String(info.downloadCount)]);
        detailExtraFacts = extra;
        renderDetailFacts();

        if (Array.isArray(info.previews) && info.previews.length) {
          const currentId = detailPreviews[detailIndex]?.id;
          item.previews = info.previews;
          detailPreviews = info.previews.slice();
          const matchedIdx = currentId ? detailPreviews.findIndex(p => p.id === currentId) : -1;
          detailIndex = matchedIdx >= 0 ? matchedIdx : 0;
          showDetailImage();
        }
      }).catch(() => {
        // Gracefully keep Subfeed metadata and previews.
      });
    }
  }

  async function install(item) {
    if (!item || installing || (installed(item) && !canUpdate(item))) return;
    const updating = !!installed(item);
    const { source, id, version } = item;
    installing = item;
    installProgress = { source, id, stage: 'downloading', loaded: 0, total: item.size || null, percent: item.size ? 0 : null };
    details.close();
    renderMods();
    try {
      const mods = await call('install_community_mod', { source, id, version });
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
    clearFailedForSource(source);
    const task = call('fetch_mod_catalog', { source }).then(list => {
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
  $('modPreviewPrev').onclick = () => {
    if (detailPreviews.length < 2) return;
    detailIndex -= 1;
    showDetailImage();
  };
  $('modPreviewNext').onclick = () => {
    if (detailPreviews.length < 2) return;
    detailIndex += 1;
    showDetailImage();
  };
  $('modPreviewRetry').onclick = () => showDetailImage(true);
  $('modPreviewStrip').onclick = e => {
    const btn = e.target.closest('button[data-preview-index]');
    if (!btn) return;
    const idx = Number(btn.dataset.previewIndex);
    if (!Number.isInteger(idx) || idx === detailIndex) return;
    detailIndex = idx;
    showDetailImage();
  };
  details.addEventListener('keydown', e => {
    if (!details.open || detailPreviews.length < 2) return;
    const tag = e.target?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      detailIndex -= 1;
      showDetailImage();
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      detailIndex += 1;
      showDetailImage();
    }
  });
  details.addEventListener('close', () => {
    detailSeq++;
    detailImageSeq++;
  });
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
      const list = await call('fetch_mod_catalog', { source });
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
  $('catalogSearch').oninput = filterChanged;
  category.addEventListener('change', filterChanged);
  sourceFilter.addEventListener('change', filterChanged);
  $('catalogSearchBar').addEventListener('clear', () => { $('catalogSearch').value = ''; filterChanged(); });
  $('catalogGrid').onclick = e => {
    const thumbBtn = e.target.closest('button.catalog-thumb[data-details]');
    if (thumbBtn) {
      showDetails(visible[thumbBtn.dataset.details]);
      return;
    }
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
