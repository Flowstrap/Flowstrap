import './components.js';
import './icons.js';
import './monet.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, confirm } from '@tauri-apps/plugin-dialog';

(function () {
  const { svg: svgIcon, hydrate: hydrateIcons } = window.FlowstrapIcons;

  const PAGE_TITLES = {
    home: '概览',
    integrations: '集成',
    engine: '引擎',
    fastflags: 'FastFlags',
    mods: 'Mods',
    appearance: '外观',
    deployment: '渠道与缓存'
  };

  const DEFAULT_STATE = {
    activePage: 'home',
    sidebarCollapsed: false,
    dirty: false,
    theme: {
      color: '#00AEC9',
      scheme: 'dark',
      variant: 'expressive',
      expressiveMotion: true,
      splashStyle: 'm3e'
    },
    integrations: {
      activityTracking: false,
      serverLocation: false,
      discordRpc: false,
      discordAppId: '',
      discordJoin: false,
      multiInstance: false
    },
    customApps: [],
    engine: {
      fps: 0,
      renderer: 'Automatic',
      lighting: 'Game',
      texture: 'Auto',
      msaa: 'Auto',
      disableShadows: false,
      disableAltEnter: false
    },
    fastFlags: [],
    ffSearch: '',
    ffCategory: 'all',
    font: 'Builder Sans',
    mods: [],
    deployment: {
      channel: 'LIVE',
      autoUpdate: true
    },
    cacheItems: [],
    recentGames: [],
    capabilities: null
  };

  const clone = obj => JSON.parse(JSON.stringify(obj));
  const isTauri = Boolean(window.__TAURI_INTERNALS__);
  let state = clone(DEFAULT_STATE);
  let activityLabel = '';
  let clientStatus = { playerRunning: false, studioRunning: false };
  let launching = false;
  let revision = 0;
  let snackTimer = null;
  let activitySync = Promise.resolve();
  let activitySyncRevision = 0;

  /* Public bridge hooks for desktop backend integration (Tauri / Electron / WebView) */
  const handlers = {
    onLaunch: null,
    onStopLaunch: null,
    onCheckUpdate: null,
    onSaveConfig: null,
    onScanCache: null,
    onCleanCache: null,
    onImportMod: null
  };

  const tauri = {
    async call(command, args) {
      if (!isTauri) return null;
      return invoke(command, args);
    },
    async hydrate() {
      if (!isTauri) return;
      try {
        let legacyConfig = null;
        try { legacyConfig = JSON.parse(localStorage.getItem('flowstrap_config_v1')); } catch (_) {}
        const backend = await this.call('load_backend_state', { legacyConfig });
        if (!backend) return;
        applyBackendSnapshot(backend);
        try { localStorage.removeItem('flowstrap_config_v1'); } catch (_) {}
        markDirty(false);
      } catch (error) {
        showStartupError(error);
      } finally {
        document.querySelector('.app-shell').inert = false;
      }
    },
    async bindEvents() {
      if (!isTauri) return;
      await listen('flowstrap:launch-progress', event => setLaunchProgress(event.payload || {}));
      await listen('flowstrap:client-state', event => {
        clientStatus = event.payload || { playerRunning: false, studioRunning: false };
        updateKPIs();
      });
      await listen('flowstrap:toast', event => {
        const payload = event.payload || {};
        showSnackbar(payload.text || '已完成', payload.icon || 'checkCircle');
      });
      await listen('flowstrap:launch-result', event => finishLaunch(event.payload || {}));
      await listen('flowstrap:update-result', event => {
        document.getElementById('menuCheckUpdate').disabled = false;
        const payload = event.payload || {};
        showSnackbar(payload.message || '已完成版本检查', payload.updateAvailable ? 'cloud' : 'checkCircle');
      });
      await listen('flowstrap:update-error', event => {
        document.getElementById('menuCheckUpdate').disabled = false;
        showSnackbar(event.payload?.message || '更新检查失败', 'alert');
      });
      await listen('flowstrap:allowlist-updated', event => {
        const payload = event.payload || {};
        state.playerAllowedFlags = Array.isArray(payload.flags) ? payload.flags : [];
        state.playerAllowlistUpdatedAt = payload.updatedAt || null;
        applyEngineCapabilities();
        renderFastFlags();
        updateKPIs();
      });
      await listen('flowstrap:recent-games-updated', event => {
        const payload = event.payload || {};
        state.recentGames = Array.isArray(payload.games) ? payload.games : state.recentGames;
        renderRecentGames();
      });
      await listen('flowstrap:activity', event => {
        const activity = event.payload || {};
        const title = activity.title || 'Roblox';
        const region = activity.region ? ` · ${activity.region}` : '';
        activityLabel = activity.active ? `${title}${region}` : '';
        updateKPIs();
        if (activity.active && activity.changed) showSnackbar(`正在游玩：${title}${region}`);
      });
    }
  };

  function showStartupError(error) {
    state.desktopReady = false;
    document.querySelector('.app-shell').inert = false;
    document.getElementById('heroTitle').textContent = '无法读取本地配置';
    document.getElementById('heroSubLine').textContent = String(error?.message || error);
    document.getElementById('topChannelText').textContent = '后端未就绪';
    for (const id of ['heroLaunchBtn', 'heroSplitToggle', 'saveConfigBtn', 'saveAndLaunchBtn', 'resetConfigBtn']) {
      document.getElementById(id).disabled = true;
    }
  }

  function mergeMods(scanned) {
    const edits = new Map(state.mods.map(m => [m.id, m.enabled]));
    state.mods = scanned.map(m => ({ ...m, enabled: edits.get(m.id) ?? m.enabled }));
    renderMods(); updateKPIs();
  }

  async function confirmAction(text) {
    return isTauri ? confirm(text, { title: 'Flowstrap', kind: 'warning' }) : window.confirm(text);
  }

  async function runOperation(event, payload) {
    let launchReserved = false;
    const handlerKey = {
      launch: 'onLaunch',
      stopLaunch: 'onStopLaunch',
      checkUpdate: 'onCheckUpdate',
      saveConfig: 'onSaveConfig',
      scanCache: 'onScanCache',
      cleanCache: 'onCleanCache',
      importMod: 'onImportMod'
    }[event];
    const handler = handlerKey ? handlers[handlerKey] : null;
    try {
      if (typeof handler === 'function') return await handler(payload);
      if (!isTauri) throw new Error('请在 Flowstrap 桌面版中使用此功能');
      if (!state.desktopReady) throw new Error('桌面后端未就绪，请检查配置后重新打开');

      if (event === 'saveConfig' || event === 'launch') {
        const snapshot = revision;
        const config = event === 'launch' ? payload.config : payload;
        if (event === 'launch') {
          await tauri.call('begin_launch');
          launchReserved = true;
        }
        await tauri.call('save_config', { config });
        if (snapshot === revision) markDirty(false);
        if (event === 'saveConfig') {
          showSnackbar('配置已保存');
        } else {
          // The worker owns version resolution, installation and any local fallback.
          await tauri.call('launch', { request: payload });
          launchReserved = false;
        }
        return true;
      }
      if (event === 'stopLaunch') {
        await tauri.call('stop_launch');
        if (launching) {
          document.getElementById('launchStepLabel').textContent = '正在取消，等待当前文件操作结束…';
          document.getElementById('stopLaunchBtn').textContent = '正在取消…';
          document.getElementById('stopLaunchBtn').disabled = true;
        }
        return true;
      }
      if (event === 'checkUpdate') {
        document.getElementById('menuCheckUpdate').disabled = true;
        showSnackbar('正在检查 Player 版本…', 'cloud');
        return await tauri.call('check_update', { channel: payload });
      }
      if (event === 'clearHistory') {
        await tauri.call('clear_history');
        state.recentGames = [];
        renderRecentGames();
        showSnackbar('已清空本地游玩记录');
        return true;
      }
      if (event === 'scanCache') {
        state.cacheItems = await tauri.call('scan_cache') || [];
        renderCacheItems(); updateKPIs();
        showSnackbar('缓存目录扫描完成');
        return state.cacheItems;
      }
      if (event === 'cleanCache') {
        if (!payload.length) { showSnackbar('请先选择要清理的缓存', 'alert'); return []; }
        if (!await confirmAction(`将删除以下目录中的文件，无法撤销：\n${payload.map(c => c.path).join('\n')}`)) return;
        state.cacheItems = await tauri.call('clean_cache', { ids: payload.map(c => c.id) }) || [];
        renderCacheItems(); updateKPIs();
        showSnackbar('已清理选中的缓存');
        return state.cacheItems;
      }
      if (event === 'scanMods') {
        mergeMods(await tauri.call('scan_mods') || []);
        showSnackbar('Mods 扫描完成');
        return state.mods;
      }
      if (event === 'openModsFolder') return await tauri.call('open_mods_folder');
      if (event === 'importMod') {
        const sourcePath = await open({ directory: true, multiple: false, title: '选择包含 content 或 shaders 的 Mod 文件夹' });
        if (!sourcePath) return null;
        mergeMods(await tauri.call('import_mod', { sourcePath }) || []);
        showSnackbar('已导入资源包，开启后于下次启动应用');
        return state.mods;
      }
      throw new Error(`未知操作：${event}`);
    } catch (error) {
      if (event === 'checkUpdate') document.getElementById('menuCheckUpdate').disabled = false;
      if (event === 'stopLaunch' && String(error?.message || error).includes('已提交')) {
        document.getElementById('launchStepLabel').textContent = '启动已提交';
        document.getElementById('launchSubStatus').textContent = '客户端已进入启动流程，无法撤回。';
        document.getElementById('stopLaunchBtn').textContent = '已提交';
        document.getElementById('stopLaunchBtn').disabled = true;
        return null;
      }
      if (event === 'launch') {
        if (launchReserved) await tauri.call('abort_launch').catch(() => {});
        finishLaunch({ mode: payload?.mode, error: error?.message || String(error) });
      }
      else showSnackbar(error?.message || String(error), 'alert');
      return null;
    }
  }

  function applyBackendSnapshot(backend) {
    if (!backend) return;
    if (backend.config) state = hydrateState(backend.config);
    state.recentGames = Array.isArray(backend.recentGames) ? backend.recentGames : state.recentGames;
    state.mods = Array.isArray(backend.mods) ? backend.mods : state.mods;
    state.cacheItems = Array.isArray(backend.cacheItems) ? backend.cacheItems : state.cacheItems;
    state.desktopReady = true;
    state.capabilities = backend.capabilities || null;
    state.playerAllowedFlags = backend.playerAllowedFlags || [];
    state.playerAllowlistUpdatedAt = backend.playerAllowlistUpdatedAt || null;
    initRender();
  }

  function applyIntegrationCapabilities() {
    for (const id of ['swActivityTracking', 'swServerLocation', 'swDiscordRpc', 'swDiscordJoin', 'swMultiInstance']) {
      const control = document.getElementById(id);
      control.disabled = false;
      control.removeAttribute('title');
    }
  }

  function applyEngineCapabilities() {
    const allowed = new Set(state.playerAllowedFlags || []);
    const allowlistDate = state.playerAllowlistUpdatedAt
      ? new Date(state.playerAllowlistUpdatedAt).toLocaleDateString()
      : '本机回退列表';
    document.getElementById('engineAllowlistStatus').textContent =
      `Player FastFlags 允许列表：${allowed.size} 项 · ${allowlistDate}。列表只作参考；Flowstrap 会尝试写入所有格式有效的设置，Roblox 可能忽略不接受的项。`;
  }

  function configureActivityRuntime() {
    if (!isTauri || !state.desktopReady) return Promise.resolve();
    const ticket = ++activitySyncRevision;
    const integrations = clone(state.integrations);
    activitySync = activitySync.catch(() => {}).then(() =>
      tauri.call('configure_activity', { integrations })
    ).catch(error => {
      if (ticket === activitySyncRevision) showSnackbar(`无法更新活动追踪：${error?.message || error}`, 'alert');
    });
    return activitySync;
  }

  function selectSegment(containerId, matches) {
    document.querySelectorAll(`#${containerId} m3e-button-segment`).forEach(segment => {
      segment.checked = matches(segment);
    });
  }

  function hydrateState(config) {
    const next = clone(DEFAULT_STATE);
    for (const [key, value] of Object.entries(config || {})) {
      if (key in next && value && typeof value === 'object' && !Array.isArray(value)) {
        next[key] = Object.assign(next[key], value);
      } else if (key in next) {
        next[key] = value;
      }
    }
    next.fastFlags = flagsToRows(config?.fastFlags || {});
    return next;
  }

  function flagsToRows(obj) {
    return Object.entries(obj || {}).map(([name, value], i) => ({
      id: `ff-backend-${i}-${name}`,
      name,
      value: value === true ? 'True' : value === false ? 'False' : String(value),
      original: value,
      category: inferFlagCategory(name)
    }));
  }

  function inferFlagCategory(name) {
    if (/Render|Graphics|MSAA|Texture|FRM|Shadow|Grass|Voxel|CSG/i.test(name)) return 'render';
    if (/UI|Fullscreen|Motion/i.test(name)) return 'ui';
    if (/Http|Network|Replication|Network/i.test(name)) return 'network';
    return 'custom';
  }

  function escapeHTML(value) {
    return String(value ?? '').replace(/[&<>"']/g, character => ({
      '&': '&amp;',
      '<': '&lt;',
      '>': '&gt;',
      '"': '&quot;',
      "'": '&#39;'
    })[character]);
  }

  function getSwitchState(el) {
    return Boolean(el?.checked);
  }

  function setSwitchState(el, value) {
    el.checked = Boolean(value);
    if (!customElements.get('m3e-switch')) el.toggleAttribute('checked', el.checked);
  }

  document.addEventListener('click', (e) => {
    const sw = e.target.closest('m3e-switch');
    if (sw && !sw.disabled && !customElements.get('m3e-switch')) {
      setSwitchState(sw, !getSwitchState(sw));
      sw.dispatchEvent(new Event('change', { bubbles: true }));
    }
    const wrap = document.getElementById('heroSplitWrap');
    if (wrap && wrap.classList.contains('open') && !e.target.closest('#heroSplitWrap')) {
      wrap.classList.remove('open');
      document.getElementById('heroSplitToggle').setAttribute('aria-expanded', 'false');
    }
  });

  function showSnackbar(text, iconName = 'checkCircle') {
    const bar = document.getElementById('snackbar');
    document.getElementById('snackbarText').textContent = text;
    document.getElementById('snackbarIcon').innerHTML = svgIcon(iconName);
    bar.classList.add('show');
    clearTimeout(snackTimer);
    snackTimer = setTimeout(() => bar.classList.remove('show'), iconName === 'alert' ? 6500 : 3000);
  }

  function markDirty(dirty = true) {
    if (dirty) revision++;
    state.dirty = dirty;
    document.getElementById('dirtyPill').classList.toggle('show', dirty);
  }

  function applyTheme() {
    const themeEl = document.getElementById('appTheme');
    themeEl.setAttribute('color', state.theme.color);
    themeEl.setAttribute('scheme', state.theme.scheme);
    themeEl.setAttribute('variant', state.theme.variant);
    themeEl.setAttribute('motion', state.theme.expressiveMotion ? 'expressive' : 'standard');

    window.FlowstrapMonet.apply(state.theme.color, state.theme.scheme, state.theme.variant);

    const isLight = state.theme.scheme === 'light';
    document.getElementById('quickThemeIcon').innerHTML = svgIcon(isLight ? 'moon' : 'sun');
    document.getElementById('customSeedPicker').value = state.theme.color;
    document.getElementById('selThemeVariant').value = state.theme.variant;
    setSwitchState(document.getElementById('swExpressiveMotion'), state.theme.expressiveMotion);

    selectSegment('schemeChips', segment => segment.dataset.scheme === state.theme.scheme);
    document.querySelectorAll('#seedSwatches .swatch-tile').forEach(btn => {
      const match = btn.dataset.color.toLowerCase() === state.theme.color.toLowerCase();
      btn.classList.toggle('active', match);
      btn.innerHTML = match ? `<span class="ico sm">${svgIcon('check')}</span>` : '';
    });

    for (const id of ['splashPreviewBox', 'launchBlock']) {
      const block = document.getElementById(id);
      block.classList.remove('style-fluent', 'style-vista', 'style-minimal');
      if (state.theme.splashStyle !== 'm3e') block.classList.add('style-' + state.theme.splashStyle);
    }
    selectSegment('splashStyleChips', segment => segment.dataset.style === state.theme.splashStyle);
  }

  function switchPage(pageId) {
    if (!PAGE_TITLES[pageId]) return;
    if (pageId !== state.activePage) document.querySelector('.scroll-area').scrollTop = 0;
    state.activePage = pageId;
    document.getElementById('topBarTitle').textContent = PAGE_TITLES[pageId];
    document.querySelectorAll('.page-view').forEach(v => v.classList.toggle('active', v.id === 'page-' + pageId));
    document.querySelectorAll('#desktopNav .rail-item').forEach(b => b.classList.toggle('active', b.dataset.page === pageId));
    document.querySelectorAll('#mobileNav .mobile-btn').forEach(b => b.classList.toggle('active', b.dataset.page === pageId));
  }

  function upsertFastFlag(name, value, category) {
    const existing = state.fastFlags.find(f => f.name === name);
    if (existing) { existing.value = String(value); delete existing.original; }
    else state.fastFlags.unshift({ id: 'ff-' + Date.now() + Math.random().toString(16).slice(2, 5), name, value: String(value), category });
  }

  const rendererFlags = {
    'Direct3D 11': 'FFlagDebugGraphicsPreferD3D11',
    'Direct3D 10': 'FFlagDebugGraphicsPreferD3D11FL10',
    Vulkan: 'FFlagDebugGraphicsPreferVulkan',
    OpenGL: 'FFlagDebugGraphicsPreferOpenGL'
  };
  const lightingFlags = {
    Voxel: 'FFlagDebugForceFutureIsBrightPhase1',
    ShadowMap: 'FFlagDebugForceFutureIsBrightPhase2',
    Future: 'FFlagDebugForceFutureIsBrightPhase3'
  };
  const textureKeys = ['DFFlagTextureQualityOverrideEnabled', 'DFIntTextureQualityOverride'];
  const altEnterKey = 'FFlagHandleAltEnterFullscreenManually';
  const msaaKey = 'FIntDebugForceMSAASamples';
  const shadowIntensityKey = 'FIntRenderShadowIntensity';

  // A preset only owns its own keys, and only when the user changes that preset.
  // Import, refresh, reopening the editor and changing FPS never remove custom flags.
  function syncEngineToFlags(key) {
    const groups = {
      renderer: Object.values(rendererFlags), lighting: Object.values(lightingFlags), texture: textureKeys,
      msaa: [msaaKey], disableShadows: [shadowIntensityKey], disableAltEnter: [altEnterKey]
    };
    if (!groups[key]) return;
    state.fastFlags = state.fastFlags.filter(f => !groups[key].includes(f.name));
    const value = state.engine[key];
    if (key === 'renderer' && rendererFlags[value]) upsertFastFlag(rendererFlags[value], 'True', 'render');
    if (key === 'lighting' && lightingFlags[value]) upsertFastFlag(lightingFlags[value], 'True', 'render');
    if (key === 'texture' && value !== 'Auto') {
      upsertFastFlag(textureKeys[0], 'True', 'render');
      upsertFastFlag(textureKeys[1], value, 'render');
    }
    if (key === 'msaa' && value !== 'Auto') upsertFastFlag(msaaKey, value, 'render');
    if (key === 'disableShadows' && value) upsertFastFlag(shadowIntensityKey, '0', 'render');
    if (key === 'disableAltEnter' && value) upsertFastFlag(altEnterKey, 'False', 'ui');
  }

  function syncFlagsToEngine() {
    const flags = buildFlagsJson();
    const yes = name => String(flags[name]).toLowerCase() === 'true';
    const choices = Object.keys(rendererFlags).filter(name => yes(rendererFlags[name]));
    state.engine.renderer = choices.length === 1 ? choices[0] : 'Automatic';
    const lighting = Object.entries(lightingFlags).filter(([, flag]) => yes(flag));
    state.engine.lighting = lighting.length === 1 ? lighting[0][0] : 'Game';
    state.engine.disableShadows = String(flags[shadowIntensityKey]) === '0';
    state.engine.disableAltEnter = String(flags[altEnterKey]).toLowerCase() === 'false';
    const texture = String(flags[textureKeys[1]]);
    state.engine.texture = yes(textureKeys[0]) && /^[0-3]$/.test(texture) ? texture : 'Auto';
    const msaa = String(flags[msaaKey]);
    state.engine.msaa = /^[124]$/.test(msaa) ? msaa : 'Auto';
    syncControls();
    if (state.desktopReady) applyEngineCapabilities();
  }

  function flagsEdited() {
    syncFlagsToEngine(); renderFastFlags(); updateKPIs(); markDirty(true);
  }

  function updateKPIs() {
    document.getElementById('kpiFps').textContent = state.engine.fps === 0 ? '默认' : String(state.engine.fps);
    document.getElementById('kpiRenderer').textContent = state.engine.renderer === 'Automatic' ? '自动渲染' : state.engine.renderer;
    document.getElementById('heroSubLine').textContent = `${state.deployment.channel} 渠道 · ${state.engine.fps === 0 ? '默认帧率' : state.engine.fps + ' FPS'} · ${state.engine.renderer === 'Automatic' ? '自动渲染' : state.engine.renderer}`;
    document.getElementById('kpiFlags').textContent = String(state.fastFlags.length);
    document.getElementById('badgeFlags').textContent = String(state.fastFlags.length);

    const enabledMods = state.mods.filter(m => m.enabled).length;
    document.getElementById('kpiMods').textContent = String(enabledMods);
    document.getElementById('badgeMods').textContent = String(enabledMods);
    document.getElementById('kpiFont').textContent = state.font;

    document.getElementById('badgeIntegrations').textContent = String(Object.values(state.integrations).filter(v => v === true).length);

    const selectedCache = state.cacheItems.reduce((s, c) => s + (c.selected ? Number(c.sizeMB ?? c.sizeMb ?? 0) : 0), 0);
    const totalCache = state.cacheItems.reduce((s, c) => s + Number(c.sizeMB ?? c.sizeMb ?? 0), 0);
    document.getElementById('kpiCache').textContent = String(Number(totalCache.toFixed(1)));
    document.getElementById('cacheTotalText').textContent = `${Number(selectedCache.toFixed(1))} MB`;

    if (state.desktopReady !== false) {
      const clientLabel = clientStatus.studioRunning ? 'Studio 运行中' : clientStatus.playerRunning ? 'Player 运行中' : '';
      const status = activityLabel || clientLabel || (launching ? '启动中' : isTauri ? state.desktopReady ? '就绪' : '正在连接' : '网页预览');
      const pill = document.getElementById('topChannelText');
      pill.textContent = `${state.deployment.channel} · ${status}`;
      pill.title = pill.textContent;
      document.getElementById('heroTitle').textContent = launching ? '正在启动' : activityLabel ? '正在游玩' : clientStatus.studioRunning ? 'Roblox Studio 运行中' : clientStatus.playerRunning ? 'Roblox 正在运行' : state.desktopReady ? 'Flowstrap 已就绪' : 'Flowstrap';
    }
    document.getElementById('splashPreviewSub').textContent = `当前已配置 ${state.fastFlags.length} 项 FastFlags`;
  }

  function renderRecentGames() {
    const el = document.getElementById('recentGamesList');
    if (!state.recentGames.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">暂无游玩记录</div><div class="item-desc">在「集成」中开启活动追踪后，新加入的体验会显示在这里；关闭追踪会立即停止记录，但不会删除已有记录。</div></div>`;
      return;
    }
    el.innerHTML = state.recentGames.map(g => `
      <div class="m3e-list-item">
        <div style="display: flex; align-items: center; gap: 16px; min-width: 0;">
          <div class="game-avatar">${escapeHTML(g.letter || (g.title || '?')[0])}</div>
          <div class="item-copy">
            <div class="item-title">${escapeHTML(g.title)}</div>
            <div class="item-desc">${escapeHTML([g.region, Number.isNaN(Date.parse(g.time)) ? g.time : new Date(g.time).toLocaleString()].filter(Boolean).join(' · '))}</div>
          </div>
        </div>
        <m3e-button variant="tonal" data-join-game="${escapeHTML(g.id || g.title)}">加入</m3e-button>
      </div>
    `).join('');
    el.querySelectorAll('[data-join-game]').forEach(btn => {
      btn.addEventListener('click', () => triggerLaunch('player', { gameId: btn.dataset.joinGame }));
    });
  }

  function renderCustomApps() {
    const el = document.getElementById('customAppsList');
    if (!state.customApps.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">暂无自定义集成</div><div class="item-desc">在上方添加启动 Roblox 时需要联动运行的外部程序</div></div>`;
      return;
    }
    el.innerHTML = state.customApps.map(app => `
      <div class="m3e-list-item">
        <div class="item-copy">
          <div class="item-title">${escapeHTML(app.name)}</div>
          <div class="item-desc" style="font-family: var(--font-mono);">${escapeHTML(app.path)}</div>
        </div>
        <div style="display: flex; align-items: center; gap: 10px;">
          <m3e-switch aria-label="${escapeHTML(app.name)}" data-toggle-app="${escapeHTML(app.id)}" ${app.enabled ? 'checked' : ''}></m3e-switch>
          <m3e-icon-button data-del-app="${escapeHTML(app.id)}" aria-label="删除">
            <span class="ico sm">${svgIcon('trash')}</span>
          </m3e-icon-button>
        </div>
      </div>
    `).join('');
    el.querySelectorAll('[data-toggle-app]').forEach(sw => {
      sw.addEventListener('change', () => {
        const item = state.customApps.find(a => a.id === sw.dataset.toggleApp);
        if (item) { item.enabled = getSwitchState(sw); markDirty(true); }
      });
    });
    el.querySelectorAll('[data-del-app]').forEach(btn => {
      btn.addEventListener('click', () => {
        state.customApps = state.customApps.filter(a => a.id !== btn.dataset.delApp);
        renderCustomApps(); markDirty(true);
        showSnackbar('已删除集成', 'trash');
      });
    });
  }

  function renderFastFlags() {
    const el = document.getElementById('ffListBody');
    const allowed = new Set(state.playerAllowedFlags);
    document.getElementById('flagSummary').textContent = state.desktopReady
      ? `Player 与 Studio 都会尝试写入 ${state.fastFlags.length} 项格式有效的设置。名单外或已失效的项目可能被 Roblox 忽略；格式无效的项目才会跳过。`
      : 'Player 与 Studio 会尝试写入格式有效的设置；名单外或已失效的项目可能被 Roblox 忽略。';
    const q = state.ffSearch.trim().toLowerCase();
    const cat = state.ffCategory;
    const filtered = state.fastFlags.filter(f =>
      (cat === 'all' || f.category === cat) &&
      (!q || f.name.toLowerCase().includes(q) || String(f.value).toLowerCase().includes(q))
    );
    if (!filtered.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">暂无 FastFlags</div><div class="item-desc">可通过上方输入框添加、导入 JSON，或在「引擎」页调整预设自动生成</div></div>`;
      return;
    }
    el.innerHTML = filtered.map(f => `
      <div class="m3e-list-item">
        <div class="item-copy">
          <div class="item-title" style="font-family: var(--font-mono); font-size: 14px; word-break: break-all;">${escapeHTML(f.name)}</div>
          ${state.desktopReady && !allowed.has(f.name) ? '<div class="item-desc">允许列表外 · 仍会尝试写入，客户端可能忽略</div>' : ''}
        </div>
        <div style="display: flex; align-items: center; gap: 10px;">
          <input class="ff-val-input" aria-label="${escapeHTML(f.name)}" data-edit-flag="${escapeHTML(f.id)}" value="${escapeHTML(f.value)}" />
          <m3e-icon-button data-del-flag="${escapeHTML(f.id)}" aria-label="删除 Flag">
            <span class="ico sm">${svgIcon('trash')}</span>
          </m3e-icon-button>
        </div>
      </div>
    `).join('');
    el.querySelectorAll('[data-edit-flag]').forEach(inp => {
      inp.addEventListener('change', () => {
        const flag = state.fastFlags.find(f => f.id === inp.dataset.editFlag);
        if (!flag) return;
        if (new TextEncoder().encode(inp.value).length > 1024) {
          inp.value = flag.value; showSnackbar('Flag 值不能超过 1024 字节', 'alert'); return;
        }
        flag.value = inp.value;
        delete flag.original;
        syncFlagsToEngine(); updateKPIs(); markDirty(true);
      });
    });
    el.querySelectorAll('[data-del-flag]').forEach(btn => {
      btn.addEventListener('click', () => {
        state.fastFlags = state.fastFlags.filter(f => f.id !== btn.dataset.delFlag);
        flagsEdited();
        showSnackbar('已删除 Flag', 'trash');
      });
    });
  }

  function renderMods() {
    const grid = document.getElementById('modsGrid');
    if (!state.mods.length) {
      grid.classList.remove('two-col');
      grid.innerHTML = `<div class="empty-block"><div class="item-title">暂无资源包</div><div class="item-desc">导入含 content 或 shaders 子目录的文件夹，或放入 Mods 目录后重新扫描。</div></div>`;
    } else {
      grid.classList.add('two-col');
      grid.innerHTML = state.mods.map(mod => `
        <div class="mod-card ${mod.enabled ? 'enabled' : ''}">
          <div style="display: flex; align-items: flex-start; justify-content: space-between; gap: 14px;">
            <div class="item-copy">
              <div class="item-title">${escapeHTML(mod.name)}</div>
              <div class="item-desc">${escapeHTML(mod.desc || '')}</div>
            </div>
            <m3e-switch aria-label="${escapeHTML(mod.name)}" data-toggle-mod="${escapeHTML(mod.id)}" ${mod.enabled ? 'checked' : ''}></m3e-switch>
          </div>
          <div class="mod-meta">
            <span>${escapeHTML(mod.files || 0)} 个文件</span>
            <span>${escapeHTML(mod.size || '')}</span>
            <span>${mod.enabled ? '已启用' : '未启用'}</span>
          </div>
        </div>
      `).join('');
      grid.querySelectorAll('[data-toggle-mod]').forEach(sw => {
        sw.addEventListener('change', () => {
          const mod = state.mods.find(m => m.id === sw.dataset.toggleMod);
          if (mod) { mod.enabled = getSwitchState(sw); renderMods(); updateKPIs(); markDirty(true); }
        });
      });
    }

    const fontMap = {
      'Builder Sans': "'Inter', 'Noto Sans SC', sans-serif",
      'Inter': "'Inter', 'Noto Sans SC', sans-serif",
      'Noto Sans SC': "'Noto Sans SC', sans-serif",
      'JetBrains Mono': "'JetBrains Mono', monospace"
    };
    document.getElementById('selFont').value = state.font;
    document.getElementById('fontPreviewSample').style.fontFamily = fontMap[state.font] || 'inherit';
  }

  function renderCacheItems() {
    const el = document.getElementById('cacheItemsList');
    if (!state.cacheItems.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">没有可清理的缓存</div><div class="item-desc">可在客户端运行或更新后重新扫描。</div></div>`;
      return;
    }
    el.innerHTML = state.cacheItems.map(item => `
      <div class="m3e-list-item">
        <div class="item-copy">
          <div class="item-title">${escapeHTML(item.name)} · ${escapeHTML(item.sizeMB ?? item.sizeMb ?? 0)} MB</div>
          <div class="item-desc" style="font-family: var(--font-mono);">${escapeHTML(item.path)}</div>
        </div>
        <m3e-switch aria-label="${escapeHTML(item.name)}" data-toggle-cache="${escapeHTML(item.id)}" ${item.selected ? 'checked' : ''}></m3e-switch>
      </div>
    `).join('');
    el.querySelectorAll('[data-toggle-cache]').forEach(sw => {
      sw.addEventListener('change', () => {
        const item = state.cacheItems.find(c => c.id === sw.dataset.toggleCache);
        if (item) { item.selected = getSwitchState(sw); updateKPIs(); }
      });
    });
  }

  function syncControls() {
    document.getElementById('discordAppId').value = state.integrations.discordAppId;
    applyIntegrationCapabilities();
    setSwitchState(document.getElementById('swActivityTracking'), state.integrations.activityTracking);
    setSwitchState(document.getElementById('swServerLocation'), state.integrations.serverLocation);
    setSwitchState(document.getElementById('swDiscordRpc'), state.integrations.discordRpc);
    setSwitchState(document.getElementById('swDiscordJoin'), state.integrations.discordJoin);
    setSwitchState(document.getElementById('swMultiInstance'), state.integrations.multiInstance);

    document.getElementById('fpsSlider').value = state.engine.fps;
    document.getElementById('fpsValueReadout').textContent = state.engine.fps === 0 ? '默认' : state.engine.fps + ' FPS';
    selectSegment('fpsPresetChips', segment => Number(segment.dataset.fps) === Number(state.engine.fps));
    document.getElementById('selRenderer').value = state.engine.renderer;
    document.getElementById('selLighting').value = state.engine.lighting;
    document.getElementById('selTexture').value = state.engine.texture;
    document.getElementById('selMsaa').value = state.engine.msaa;
    setSwitchState(document.getElementById('swDisableShadows'), state.engine.disableShadows);
    setSwitchState(document.getElementById('swDisableAltEnter'), state.engine.disableAltEnter);

    document.getElementById('selChannel').value = state.deployment.channel;
    setSwitchState(document.getElementById('swAutoUpdate'), state.deployment.autoUpdate);
  }

  function setLaunchLogCollapsed(collapsed) {
    const block = document.getElementById('launchBlock');
    const button = document.getElementById('toggleLaunchLogBtn');
    block.classList.toggle('logs-collapsed', collapsed);
    button.setAttribute('aria-expanded', String(!collapsed));
    button.setAttribute('aria-label', collapsed ? '展开启动日志' : '收起启动日志');
    button.title = collapsed ? '展开启动日志' : '收起启动日志';
    document.getElementById('launchLogToggleIcon').innerHTML = svgIcon(collapsed ? 'chevronDown' : 'chevronUp');
    document.getElementById('launchLogBox').hidden = collapsed;
  }

  function setLaunchProgress({ visible = true, pct = 0, title = '正在启动...', sub = '', logLine = '' }) {
    const block = document.getElementById('launchBlock');
    const bar = document.getElementById('launchProgressBar');
    block.classList.toggle('visible', visible);
    const reopen = document.getElementById('showLaunchLogBtn');
    reopen.classList.toggle('visible', !visible);
    reopen.setAttribute('aria-expanded', String(visible));
    document.getElementById('launchStepLabel').textContent = title;
    document.getElementById('launchSubStatus').textContent = sub;
    document.getElementById('launchPctLabel').textContent = `${pct}%`;
    bar.setAttribute('value', String(pct));
    bar.style.setProperty('--fallback-pct', `${pct}%`);
    try { bar.value = pct; } catch (_) {}
    if (logLine) {
      const logBox = document.getElementById('launchLogBox');
      const div = document.createElement('div');
      div.textContent = logLine;
      logBox.appendChild(div);
      logBox.scrollTop = logBox.scrollHeight;
    }
  }

  function setLaunching(value) {
    launching = value;
    for (const id of ['heroLaunchBtn', 'heroSplitToggle', 'saveAndLaunchBtn', 'resetConfigBtn']) {
      document.getElementById(id).disabled = value;
    }
    const button = document.getElementById('stopLaunchBtn');
    button.textContent = value ? '取消启动' : '收起';
    button.setAttribute('aria-label', value ? '取消启动' : '收起启动信息');
    button.disabled = false;
    document.getElementById('launchBlock').classList.toggle('finished', !value);
    updateKPIs();
  }

  function finishLaunch({started, error, warnings = [], mode}) {
    setLaunching(false);
    const client = mode === 'studio' ? 'Roblox Studio' : 'Roblox Player';
    const cancelled = error === '启动流程已取消';
    const title = started ? `${client} 已启动` : cancelled ? '启动已取消' : '启动失败';
    const sub = started ? warnings.join('；') || '已检测到客户端进程' : error || '未能启动客户端';
    document.getElementById('launchBlock').classList.toggle('success', Boolean(started));
    setLaunchProgress({ title, sub, pct: started ? 100 : 0, logLine: `${title} · ${sub}` });
    if (!started) document.getElementById('launchPctLabel').textContent = '';
    if (state.activePage !== 'home') showSnackbar(`${title} · ${sub}`, started && !warnings.length ? 'checkCircle' : 'alert');
    if (started) void tauri.call('scan_cache').then(items => {
      if (items) window.FlowstrapAPI.setCacheItems(items);
    }).catch(() => {});
  }

  async function triggerLaunch(mode = 'player', extra = {}) {
    if (launching || state.desktopReady === false) return;
    if (!isTauri && !handlers.onLaunch) { showSnackbar('网页仅供预览，请使用桌面版启动 Roblox', 'alert'); return; }
    if ((mode === 'multi' || (mode === 'player' && state.integrations.multiInstance)) &&
        !await confirmAction('客户端可能拒绝新实例或关闭已有窗口。仍尝试启动吗？')) return;
    if (launching) return;
    switchPage('home');
    document.querySelector('.scroll-area').scrollTop = 0;
    setLaunching(true);
    document.getElementById('launchBlock').classList.remove('success');
    setLaunchLogCollapsed(false);
    document.getElementById('launchLogBox').replaceChildren();
    setLaunchProgress({
      visible: true,
      pct: 2,
      title: `正在准备启动 (${mode})`,
      sub: isTauri ? '正在检查本地客户端与启动设置' : '桌面后端未连接',
      logLine: `[Flowstrap] launch ${mode} · ${state.deployment.channel}`
    });
    await runOperation('launch', { mode, config: getConfig(), ...extra });
    if (handlers.onLaunch && launching) setLaunching(false);
  }

  function buildFlagsJson() {
    const obj = Object.create(null);
    state.fastFlags.forEach(f => {
      if ('original' in f) obj[f.name] = f.original;
      else if (f.value === 'True') obj[f.name] = true;
      else if (f.value === 'False') obj[f.name] = false;
      else if (/^-?\d+$/.test(f.value) && Number.isSafeInteger(Number(f.value))) obj[f.name] = Number(f.value);
      else obj[f.name] = f.value;
    });
    return obj;
  }

  function getConfig() {
    return {
      theme: clone(state.theme),
      integrations: clone(state.integrations),
      customApps: clone(state.customApps),
      engine: clone(state.engine),
      fastFlags: buildFlagsJson(),
      mods: clone(state.mods),
      recentGames: clone(state.recentGames),
      font: state.font,
      deployment: clone(state.deployment)
    };
  }

  function openJsonModal() {
    document.getElementById('jsonModalTextarea').value = JSON.stringify(buildFlagsJson(), null, 2);
    document.getElementById('jsonHint').textContent = '复制可导出配置。应用导入会替换编辑器中的全部项目，保存配置后生效。';
    document.getElementById('jsonModal').showModal();
  }

  function bindEvents() {
    document.querySelectorAll('#desktopNav .rail-item, #mobileNav .mobile-btn').forEach(btn => {
      btn.addEventListener('click', () => switchPage(btn.dataset.page));
    });
    document.querySelectorAll('.shape-tile[data-jump]').forEach(b => {
      b.addEventListener('click', () => switchPage(b.dataset.jump));
    });

    function toggleRail() {
      state.sidebarCollapsed = !state.sidebarCollapsed;
      document.getElementById('navRail').classList.toggle('collapsed', state.sidebarCollapsed);
      document.getElementById('collapseIcon').innerHTML = svgIcon(state.sidebarCollapsed ? 'panelLeftOpen' : 'panelLeftClose');
    }
    document.getElementById('brandToggleBtn').addEventListener('click', toggleRail);
    document.getElementById('collapseRailBtn').addEventListener('click', toggleRail);

    document.getElementById('quickThemeBtn').addEventListener('click', () => {
      state.theme.scheme = state.theme.scheme === 'light' ? 'dark' : 'light';
      applyTheme(); markDirty(true);
    });

    const splitWrap = document.getElementById('heroSplitWrap');
    const splitToggle = document.getElementById('heroSplitToggle');
    function closeSplit() {
      splitWrap.classList.remove('open');
      splitToggle.setAttribute('aria-expanded', 'false');
    }
    document.getElementById('heroLaunchBtn').addEventListener('click', () => { closeSplit(); triggerLaunch('player'); });
    splitToggle.addEventListener('click', () => {
      const open = splitWrap.classList.toggle('open');
      splitToggle.setAttribute('aria-expanded', String(open));
    });
    document.getElementById('menuLaunchStudio').addEventListener('click', () => { closeSplit(); triggerLaunch('studio'); });
    document.getElementById('menuLaunchMulti').addEventListener('click', () => { closeSplit(); triggerLaunch('multi'); });
    document.getElementById('menuCheckUpdate').addEventListener('click', () => {
      closeSplit();
      void runOperation('checkUpdate', state.deployment.channel);
    });

    document.getElementById('stopLaunchBtn').addEventListener('click', () => {
      if (launching) void runOperation('stopLaunch');
      else {
        document.getElementById('launchBlock').classList.remove('visible');
        document.getElementById('showLaunchLogBtn').classList.add('visible');
        document.getElementById('showLaunchLogBtn').setAttribute('aria-expanded', 'false');
      }
    });
    document.getElementById('showLaunchLogBtn').addEventListener('click', () => {
      switchPage('home');
      const block = document.getElementById('launchBlock');
      block.classList.add('visible');
      const reopen = document.getElementById('showLaunchLogBtn');
      reopen.classList.remove('visible');
      reopen.setAttribute('aria-expanded', 'true');
      setLaunchLogCollapsed(false);
      block.scrollIntoView({ block: 'nearest' });
    });
    document.getElementById('toggleLaunchLogBtn').addEventListener('click', () => {
      setLaunchLogCollapsed(!document.getElementById('launchBlock').classList.contains('logs-collapsed'));
    });

    document.getElementById('clearHistoryBtn').addEventListener('click', async () => {
      if (state.recentGames.length && await confirmAction('清空所有本地游玩记录？')) await runOperation('clearHistory');
    });

    [['swActivityTracking', 'activityTracking'], ['swServerLocation', 'serverLocation'],
     ['swDiscordRpc', 'discordRpc'], ['swDiscordJoin', 'discordJoin'], ['swMultiInstance', 'multiInstance']]
      .forEach(([id, key]) => {
        document.getElementById(id).addEventListener('change', e => {
          state.integrations[key] = getSwitchState(e.target);
          if (key === 'discordJoin' && state.integrations.discordJoin) state.integrations.discordRpc = true;
          if (state.integrations.serverLocation || state.integrations.discordRpc) state.integrations.activityTracking = true;
          if (key === 'activityTracking' && !getSwitchState(e.target)) {
            state.integrations.activityTracking = false;
            state.integrations.serverLocation = false;
            state.integrations.discordRpc = false;
            state.integrations.discordJoin = false;
          }
          if (key === 'discordRpc' && !state.integrations.discordRpc) state.integrations.discordJoin = false;
          syncControls();
          updateKPIs(); markDirty(true);
          void configureActivityRuntime();
        });
      });

    document.getElementById('discordAppId').addEventListener('input', e => {
      state.integrations.discordAppId = e.target.value.trim();
      markDirty(true);
    });
    document.getElementById('discordAppId').addEventListener('change', () => void configureActivityRuntime());

    document.getElementById('chooseAppBtn').addEventListener('click', async () => {
      if (!isTauri) return showSnackbar('请在桌面版选择本地程序', 'alert');
      try {
        const path = await open({ multiple: false, filters: [{ name: 'Windows 程序', extensions: ['exe'] }] });
        if (!path) return;
        document.getElementById('customAppPath').value = path;
        document.getElementById('customAppName').value ||= path.split(/[\\/]/).pop().replace(/\.exe$/i, '');
      } catch (error) { showSnackbar(String(error), 'alert'); }
    });
    document.getElementById('addCustomAppBtn').addEventListener('click', async () => {
      const n = document.getElementById('customAppName');
      const p = document.getElementById('customAppPath');
      if (!n.value.trim() || !p.value.trim()) { showSnackbar('请填写名称与路径', 'alert'); return; }
      const path = p.value.trim().replace(/^"(.*)"$/, '$1');
      if (!/^[a-z]:[\\/][^"<>|:*?]+\.exe$/i.test(path)) return showSnackbar('请选择本机 .exe 文件，不能附加命令或参数', 'alert');
      if (state.customApps.some(item => item.path.toLowerCase() === path.toLowerCase())) return showSnackbar('该程序已经添加', 'alert');
      if (!await confirmAction(`每次启动客户端时也将运行以下程序，请仅添加可信文件：\n${path}`)) return;
      state.customApps.unshift({ id: 'app-' + Date.now(), name: n.value.trim(), path, enabled: true });
      n.value = ''; p.value = '';
      renderCustomApps(); markDirty(true);
      showSnackbar('已添加集成');
    });

    document.getElementById('fpsSlider').addEventListener('input', e => {
      state.engine.fps = Number(e.target.value);
      syncControls(); updateKPIs(); markDirty(true);
    });
    document.querySelectorAll('#fpsPresetChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.engine.fps = Number(btn.dataset.fps);
        syncControls(); updateKPIs(); markDirty(true);
      });
    });
    ['selRenderer', 'selLighting', 'selTexture', 'selMsaa'].forEach(id => {
      document.getElementById(id).addEventListener('change', e => {
        const k = id === 'selRenderer' ? 'renderer' : id === 'selLighting' ? 'lighting' : id === 'selTexture' ? 'texture' : 'msaa';
        state.engine[k] = e.target.value;
        syncEngineToFlags(k); renderFastFlags(); updateKPIs(); markDirty(true);
      });
    });
    document.getElementById('swDisableShadows').addEventListener('change', e => {
      state.engine.disableShadows = getSwitchState(e.target);
      syncEngineToFlags('disableShadows'); renderFastFlags(); updateKPIs(); markDirty(true);
    });
    document.getElementById('swDisableAltEnter').addEventListener('change', e => {
      state.engine.disableAltEnter = getSwitchState(e.target);
      syncEngineToFlags('disableAltEnter'); renderFastFlags(); updateKPIs(); markDirty(true);
    });

    document.getElementById('ffSearchInput').addEventListener('input', e => { state.ffSearch = e.target.value; renderFastFlags(); });
    document.querySelectorAll('#ffFilterChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.ffCategory = btn.dataset.cat;
        selectSegment('ffFilterChips', segment => segment === btn);
        renderFastFlags();
      });
    });
    document.getElementById('addFlagBtn').addEventListener('click', () => {
      const n = document.getElementById('newFlagName');
      const v = document.getElementById('newFlagValue');
      if (!n.value.trim() || !v.value.trim()) { showSnackbar('请填写 Flag 名称和值', 'alert'); return; }
      if (!/^[A-Za-z][A-Za-z0-9_]{0,159}$/.test(n.value.trim()) || new TextEncoder().encode(v.value.trim()).length > 1024) {
        return showSnackbar('名称须以字母开头，仅含字母、数字、下划线，值不超过 1024 字节', 'alert');
      }
      if (state.fastFlags.length >= 4096 && !state.fastFlags.some(f => f.name === n.value.trim())) return showSnackbar('最多添加 4096 项', 'alert');
      upsertFastFlag(n.value.trim(), v.value.trim(), inferFlagCategory(n.value.trim()));
      n.value = ''; v.value = '';
      flagsEdited();
      showSnackbar('已添加 FastFlag');
    });

    document.getElementById('selFont').addEventListener('change', e => {
      state.font = e.target.value;
      renderMods(); updateKPIs(); markDirty(true);
    });

    document.querySelectorAll('#seedSwatches .swatch-tile').forEach(btn => {
      btn.addEventListener('click', () => { state.theme.color = btn.dataset.color; applyTheme(); markDirty(true); });
    });
    document.getElementById('customSeedPicker').addEventListener('input', e => {
      state.theme.color = e.target.value; applyTheme(); markDirty(true);
    });
    document.querySelectorAll('#schemeChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => { if (!btn.checked) return; state.theme.scheme = btn.dataset.scheme; applyTheme(); markDirty(true); });
    });
    document.getElementById('selThemeVariant').addEventListener('change', e => {
      state.theme.variant = e.target.value; applyTheme(); markDirty(true);
    });
    document.getElementById('swExpressiveMotion').addEventListener('change', e => {
      state.theme.expressiveMotion = getSwitchState(e.target); applyTheme(); markDirty(true);
    });
    document.querySelectorAll('#splashStyleChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => { if (!btn.checked) return; state.theme.splashStyle = btn.dataset.style; applyTheme(); markDirty(true); });
    });

    document.getElementById('selChannel').addEventListener('change', e => {
      state.deployment.channel = e.target.value; updateKPIs(); markDirty(true);
      showSnackbar(`已切换渠道至 ${state.deployment.channel}`);
    });
    document.getElementById('swAutoUpdate').addEventListener('change', e => {
      state.deployment.autoUpdate = getSwitchState(e.target); markDirty(true);
    });
    document.getElementById('cleanCacheBtn').addEventListener('click', () => {
      void runOperation('cleanCache', state.cacheItems.filter(c => c.selected));
    });
    document.getElementById('rescanCacheBtn').addEventListener('click', () => {
      void runOperation('scanCache');
    });

    document.getElementById('rescanModsBtn').addEventListener('click', () => { void runOperation('scanMods'); });
    document.getElementById('openModsFolderBtn').addEventListener('click', () => { void runOperation('openModsFolder'); });
    document.getElementById('importModBtn').addEventListener('click', () => { void runOperation('importMod'); });

    document.getElementById('saveConfigBtn').addEventListener('click', () => void runOperation('saveConfig', getConfig()));
    document.getElementById('saveAndLaunchBtn').addEventListener('click', () => void triggerLaunch('player'));
    document.getElementById('resetConfigBtn').addEventListener('click', async () => {
      if (!await confirmAction('重置并保存所有设置？保留本地游玩记录和已导入文件，下次启动时恢复默认资源。')) return;
      const previous = state;
      state = {
        ...clone(DEFAULT_STATE), activePage: previous.activePage, sidebarCollapsed: previous.sidebarCollapsed,
        desktopReady: previous.desktopReady, capabilities: previous.capabilities,
        playerAllowedFlags: previous.playerAllowedFlags, playerAllowlistUpdatedAt: previous.playerAllowlistUpdatedAt,
        cacheItems: previous.cacheItems, recentGames: previous.recentGames,
        mods: previous.mods.map(m => ({ ...m, enabled: false }))
      };
      if (!await runOperation('saveConfig', getConfig())) { state = previous; return; }
      document.getElementById('ffSearchInput').value = '';
      selectSegment('ffFilterChips', segment => segment.dataset.cat === 'all');
      initRender();
    });

    document.getElementById('openJsonBtn').addEventListener('click', openJsonModal);
    document.getElementById('importFlagsBtn').addEventListener('click', openJsonModal);
    document.getElementById('exportFlagsBtn').addEventListener('click', openJsonModal);
    const dialog = document.getElementById('jsonModal');
    const editor = document.getElementById('jsonModalTextarea');
    const hint = document.getElementById('jsonHint');
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      const outside = e => {
        const r = dialog.getBoundingClientRect();
        return e.target === dialog && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom);
      };
      let pressedOutside = false;
      dialog.addEventListener('pointerdown', e => { pressedOutside = outside(e); });
      dialog.addEventListener('pointerup', e => { if (pressedOutside && outside(e)) dialog.close(); });
    }
    document.getElementById('copyJsonBtn').addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(editor.value);
        hint.textContent = '已复制到剪贴板';
      } catch (_) {
        editor.focus(); editor.select();
        hint.textContent = '无法自动复制，已选中内容，请按 Ctrl+C 复制。';
      }
    });
    document.getElementById('applyJsonImportBtn').addEventListener('click', async () => {
      try {
        const source = editor.value;
        const parsed = JSON.parse(source);
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('请输入由 Flag 名称和值组成的 JSON 对象');
        const entries = Object.entries(parsed);
        if (entries.length > 4096) throw new Error('最多导入 4096 项');
        const invalid = entries.find(([name, value]) =>
          !/^[A-Za-z][A-Za-z0-9_]{0,159}$/.test(name) ||
          !['boolean', 'number', 'string'].includes(typeof value) ||
          (typeof value === 'number' && (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value)))) ||
          (typeof value === 'string' && new TextEncoder().encode(value).length > 1024)
        );
        if (invalid) throw new Error(`「${invalid[0].slice(0, 80)}」名称或值无效，请检查格式和长度`);
        const validation = await tauri.call('validate_fast_flags', { mode: 'player', flags: parsed });
        if (!dialog.open || source !== editor.value) return;
        const currentFlags = buildFlagsJson();
        const unchanged = Object.keys(parsed).length === Object.keys(currentFlags).length &&
          Object.entries(parsed).every(([name, value]) =>
            Object.prototype.hasOwnProperty.call(currentFlags, name) && currentFlags[name] === value
          );
        if (!unchanged) {
          state.fastFlags = flagsToRows(parsed);
          flagsEdited();
        }
        dialog.close();
        const rejected = validation?.rejected?.length;
        showSnackbar(`已导入 ${entries.length} 项${rejected ? `，其中 ${rejected} 项格式无效` : ''}`);
      } catch (error) {
        hint.textContent = error instanceof SyntaxError ? `JSON 语法无效，请检查括号、引号和逗号。${error.message}` : String(error.message || error);
      }
    });
  }

  function initRender() {
    hydrateIcons();
    applyTheme();
    syncFlagsToEngine();
    renderRecentGames();
    renderCustomApps();
    renderFastFlags();
    renderMods();
    renderCacheItems();
    updateKPIs();
    switchPage(state.activePage);
  }

  /* Expose clean API for Tauri / Electron / Custom Backend */
  window.FlowstrapAPI = {
    getConfig,
    on(event, fn) {
      const map = {
        launch: 'onLaunch',
        stopLaunch: 'onStopLaunch',
        checkUpdate: 'onCheckUpdate',
        saveConfig: 'onSaveConfig',
        scanCache: 'onScanCache',
        cleanCache: 'onCleanCache',
        importMod: 'onImportMod'
      };
      if (map[event]) handlers[map[event]] = fn;
    },
    setRecentGames(list) { state.recentGames = Array.isArray(list) ? list : []; renderRecentGames(); },
    setMods(list) { state.mods = Array.isArray(list) ? list : []; renderMods(); updateKPIs(); },
    setCacheItems(list) { state.cacheItems = Array.isArray(list) ? list : []; renderCacheItems(); updateKPIs(); },
    setFastFlags(obj) {
      state.fastFlags = flagsToRows(obj);
      syncFlagsToEngine();
      renderFastFlags(); updateKPIs();
    },
    setLaunchProgress,
    toast: showSnackbar
  };

  bindEvents();
  document.querySelectorAll('m3e-switch[id], m3e-select[id]').forEach(control => {
    const title = control.closest('.m3e-list-item')?.querySelector('.item-title');
    if (title) control.setAttribute('aria-label', title.textContent);
  });
  initRender();
  if (isTauri) {
    document.querySelector('.app-shell').inert = true;
    void tauri.bindEvents().then(() => tauri.hydrate()).catch(showStartupError);
  } else {
    document.getElementById('engineAllowlistStatus').textContent = '网页预览模式。请在桌面版中获取 Player 允许列表、保存或启动。';
  }
})();
