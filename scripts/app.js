import { getLocalePref, onLocaleChange, setLocale } from './i18n.js';
import "./release-guard.js";
import { version as appVersion } from '../package.json';
import './components.js';
import { createModCatalog } from './mod-catalog.js';
import { createAccountsManager } from './accounts.js';
import { bindLinker } from './linker.js';
import { createOverlaySettings, overlayDefaults } from './overlay-settings.js';
import { bindChoice } from './overlay-controls.js';
import { mountBanner } from './banner-view.js';
import { detectChannelFromVersion } from './release-banner.js';
import './icons.js';
import './monet.js';
import { getTimeColor, localClock, shuffleTimeColor, timePeriodAt, TIME_PERIODS } from './time-palette.js';
import { createGameFonts, fontLabel, fontMetadata } from './game-fonts.js';
import { createRobloxStorage } from './roblox-storage.js';
import { createLaunchWindow } from './launch-window.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, confirm } from '@tauri-apps/plugin-dialog';
import { getCurrentWindow } from '@tauri-apps/api/window';

(function () {
  const { svg: svgIcon, hydrate: hydrateIcons } = window.FlowstrapIcons;

  const PAGE_TITLES = {
    home: '概览',
    accounts: '启动账号',
    integrations: '集成',
    engine: '引擎',
    fastflags: 'FastFlags',
    mods: 'Mods',
    appearance: '外观',
    about: '关于',
    credits: '鸣谢',
    deployment: '渠道与缓存'
  };

  const CHANNEL_DESCRIPTIONS = {
    LIVE: 'LIVE 为官方正式分支，日常游玩最稳定',
    zlive: 'zlive 为预发布测试分支，略早于正式版推送更新',
    zcanary: 'zcanary 为金丝雀实验分支，可能存在不稳定变更',
    zintegration: 'zintegration 为内部集成分支，仅建议排查兼容性时使用'
  };

  const APP_CHANNELS = {
    daily: { hint: '每日构建版，第一时间体验最新改动，可能不太稳定。', empty: '暂无可用的 Daily 构建。' },
    alpha: { hint: '公开测试版，提前体验新功能，适合日常尝鲜。', empty: '暂未发布 Alpha 版。' },
    stable: { hint: '正式稳定版，经过完整验证，日常使用最省心。', empty: '暂未发布正式版，保留当前版本。' }
  };

  const OFFICIAL_LINKS = {
    website: 'https://flowstrap.app',
    github: 'https://github.com/Flowstrap/Flowstrap',
    afdian: 'https://afdian.com/a/Yatmt',
    qq_group: 'https://qm.qq.com/q/bBTqDm2XL2',
    license: 'https://github.com/Flowstrap/Flowstrap/blob/main/LICENSE'
  };

  const FALLBACK_ALLOWED_FLAGS = [
    'DFIntCSGLevelOfDetailSwitchingDistance',
    'DFIntCSGLevelOfDetailSwitchingDistanceL12',
    'DFIntCSGLevelOfDetailSwitchingDistanceL23',
    'DFIntCSGLevelOfDetailSwitchingDistanceL34',
    'FFlagHandleAltEnterFullscreenManually',
    'DFFlagTextureQualityOverrideEnabled',
    'DFIntTextureQualityOverride',
    'FIntDebugForceMSAASamples',
    'DFFlagDisableDPIScale',
    'FFlagDebugGraphicsPreferD3D11',
    'FFlagDebugSkyGray',
    'DFFlagDebugPauseVoxelizer',
    'DFIntDebugFRMQualityLevelOverride',
    'FIntFRMMaxGrassDistance',
    'FIntFRMMinGrassDistance',
    'FFlagDebugGraphicsPreferVulkan',
    'FFlagDebugGraphicsPreferOpenGL',
    'FIntGrassMovementReducedMotionFactor'
  ];

  const DEFAULT_STATE = {
    activePage: 'home',
    sidebarCollapsed: false,
    keepInBackground: false,
    appUpdateChannel: detectChannelFromVersion(appVersion),
    dirty: false,
    theme: {
      color: '#00AEC9',
      colorMode: 'fixed',
      scheme: 'dark',
      variant: 'expressive',
      expressiveMotion: true,
      splashStyle: 'm3e'
    },
    contrast: 'standard',
    overlay: overlayDefaults,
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
      resolutionMode: 'default',
      resolutionWidth: 1920,
      resolutionHeight: 1080,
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
    modsSearch: '',
    font: 'Builder Sans',
    customFont: null,
    fontScope: 'all',
    mods: [],
    modCatalog: { sources: [], autoCheck: true },
    deployment: {
      channel: 'LIVE',
      autoUpdate: true,
      pinnedPlayerVersion: '',
      pinnedStudioVersion: '',
      robloxNetworkMode: 'auto',
      relayProcessName: 'RobloxPlayerLauncher.exe'
    },
    cacheItems: [],
    recentGames: [],
    pinnedPlaces: [],
    capabilities: null,
    playerAllowedFlags: [...FALLBACK_ALLOWED_FLAGS],
    playerAllowlistUpdatedAt: null,
    lastUpdateInfo: null
  };

  const clone = obj => JSON.parse(JSON.stringify(obj));
  const isTauri = Boolean(window.__TAURI_INTERNALS__);
  let state = clone(DEFAULT_STATE);
  let activityLabel = '';
  let clientStatus = { playerRunning: false, studioRunning: false };
  let launching = false;
  let updatingPlayer = false;
  let demoTimer = null;
  let launchReady = false;
  let cancelRequested = false;
  let joinStatus = null;
  const splash = createLaunchWindow({
    desktop: isTauri,
    report: error => showSnackbar(`窗口操作失败：${error?.message || error}`, 'alert'),
    onCancel(demo) {
      if (demo) return finishLaunch({ error: '启动流程已取消' });
      cancelRequested = true;
      if (launchReady) void runOperation('stopLaunch');
    }
  });
  const gameFonts = createGameFonts({
    desktop: isTauri,
    getState: () => state,
    changed() { updateKPIs(); markDirty(true); }
  });
  let revision = 0;
  let snackTimer = null;
  let activitySync = Promise.resolve();
  let activitySyncRevision = 0;
  const overlay = createOverlaySettings({
    desktop: isTauri, state: () => state, dirty: markDirty,
    error: text => showSnackbar(text, 'alert'),
    rpc(active) {
      state.integrations.discordRpc = active;
      if (!active) state.integrations.discordJoin = false;
      syncControls();
      updateKPIs();
      markDirty();
      void configureActivityRuntime();
    },
    async rejoin(rejoinJob, rematch = false) {
      if (!rejoinJob || launching || splash.active) return;
      try {
        const main = getCurrentWindow();
        if (await main.isMinimized()) await main.unminimize();
      } catch (error) { showSnackbar(String(error), 'alert'); }
      await triggerLaunch('player', { rejoinJob, rematch });
    }
  });

  // Load local-only UI preferences (contrast & pinned places) safely
  try {
    const savedContrast = localStorage.getItem('flowstrap_contrast_v1');
    if (['standard', 'medium', 'high'].includes(savedContrast)) state.contrast = savedContrast;
    const savedPins = JSON.parse(localStorage.getItem('flowstrap_pinned_places_v1') || '[]');
    if (Array.isArray(savedPins)) state.pinnedPlaces = savedPins.filter(p => p && /^\d+$/.test(String(p.id))).slice(0, 12);
  } catch (_) {}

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

  // Keep the title bar usable even while the backend is loading.
  function setAppLoading(loading) {
    document.querySelectorAll('.nav-rail, .top-bar-right, .scroll-area, .floating-toolbar-dock, .mobile-bar')
      .forEach(element => { element.inert = loading; });
  }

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
        catalog.startup();
        void accounts.load({ preserveSelection: false });
        try { localStorage.removeItem('flowstrap_config_v1'); } catch (_) {}
        markDirty(false);
        const link = backend.capabilities?.protocolLaunch;
        if (link?.Err) showSnackbar(link.Err, 'alert');
        else if (link?.Ok) void triggerLaunch('player', { fromProtocol: true });
      } catch (error) {
        showStartupError(error);
      } finally {
        setAppLoading(false);
      }
    },
    async bindEvents() {
      if (!isTauri) return;
      await overlay.events();
      await listen('flowstrap:storage-progress', event => storage.progress(event.payload));
      await listen('flowstrap:mod-progress', event => catalog.progress(event.payload));
      await listen('flowstrap:accounts-changed', () => { void accounts.refreshFromBackend(); });
      await listen('flowstrap:account-login-status', event => accounts.setLoginStatus(event.payload));
      await listen('flowstrap:launch-progress', event => setLaunchProgress(event.payload || {}));
      await listen('flowstrap:client-state', event => {
        const before = selectedInstallation();
        const previous = clientStatus;
        clientStatus = { ...clientStatus, ...event.payload };
        const current = selectedInstallation();
        if (current?.player !== before?.player) clearUpdateInfo();
        if (previous.playerRunning !== clientStatus.playerRunning || previous.studioRunning !== clientStatus.studioRunning ||
            current?.player !== before?.player || current?.studio !== before?.studio) updateKPIs();
      });
      await listen('flowstrap:toast', event => {
        const payload = event.payload || {};
        showSnackbar(payload.text || '已完成', payload.icon || 'checkCircle');
      });
      await listen('flowstrap:protocol-launch', event => {
        const link = event.payload;
        if (link?.Err) showSnackbar(link.Err, 'alert');
        else if (link?.Ok) void triggerLaunch('player', { fromProtocol: true });
      });
      await listen('flowstrap:launch-result', event => finishLaunch(event.payload || {}));
      await listen('flowstrap:update-result', event => finishPlayerUpdate(event.payload, true));
      await listen('flowstrap:update-error', event => finishPlayerUpdate(event.payload, false));
      await listen('flowstrap:allowlist-updated', event => {
        const payload = event.payload || {};
        state.playerAllowedFlags = Array.isArray(payload.flags) && payload.flags.length ? payload.flags : [...FALLBACK_ALLOWED_FLAGS];
        state.playerAllowlistUpdatedAt = payload.updatedAt || null;
        populateAllowlistDatalist();
        applyEngineCapabilities();
        renderFastFlags();
        updateKPIs();
      });
      await listen('flowstrap:app-update-progress', event => {
        const { requestId, percent, version } = event.payload;
        if (!appUpdateBusy || requestId !== updateTicket || !Number.isFinite(percent)) return;
        // The native downloader emits 0 before opening the connection. Don't
        // wait for a large package to finish before showing the update.
        if (version && version !== availableUpdate?.toVersion) {
          showUpdateArtwork({ channel: state.appUpdateChannel, fromVersion: installedVersion, toVersion: version });
        }
        homeUpdateTitle.textContent = percent >= 100 ? '正在校验安装包' : `正在下载更新 · ${percent}%`;
        const bar = document.getElementById('appUpdateProgress');
        bar.hidden = false;
        appStatus.setAttribute('aria-busy', 'true');
        bar.value = percent;
        setAppUpdateVisualState(percent >= 100 ? 'verifying' : 'downloading', percent);
        document.getElementById('appUpdateStatusLine').textContent = percent >= 100
          ? `正在校验 v${version} 安装包` : `正在下载 v${version} · ${percent}%`;
      });
      await listen('flowstrap:recent-games-updated', event => {
        const payload = event.payload || {};
        state.recentGames = Array.isArray(payload.games) ? payload.games : state.recentGames;
        renderRecentGames();
      });
      await listen('flowstrap:discord-join', event => {
        joinStatus = state.integrations.discordJoin ? event.payload : null;
        renderJoinStatus();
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

  const storage = createRobloxStorage({
    desktop: isTauri, call: tauri.call.bind(tauri), notify: showSnackbar,
    busy() {
      if (launching || splash.active || downloadingCustomVersion) return '请等待当前任务完成';
      if (clientStatus.playerRunning || clientStatus.studioRunning) return '请先关闭 Roblox Player 和 Studio';
    },
    onMoved() {
      clearUpdateInfo();
      window.FlowstrapAPI.setCacheItems([]);
      void tauri.call('scan_cache').then(items => window.FlowstrapAPI.setCacheItems(items))
        .catch(() => showSnackbar('安装位置已更新，请重新扫描缓存', 'alert'));
    }
  });

  function setUpdateButtonsDisabled(disabled) {
    for (const id of ['menuCheckUpdate', 'checkUpdatePageBtn']) {
      const el = document.getElementById(id);
      if (el) el.disabled = disabled;
    }
  }

  function showStartupError(error) {
    state.desktopReady = false;
    setAppLoading(false);
    document.getElementById('heroTitle').textContent = '无法读取本地配置';
    document.getElementById('heroSubLine').textContent = String(error?.message || error);
    document.getElementById('topChannelText').textContent = '后端未就绪';
    for (const id of ['heroLaunchBtn', 'heroSplitToggle', 'saveConfigBtn', 'saveAndLaunchBtn', 'resetConfigBtn']) {
      const el = document.getElementById(id);
      if (el) el.disabled = true;
    }
  }

  function mergeMods(scanned) {
    const edits = new Map(state.mods.map(m => [m.id, m.enabled]));
    state.mods = scanned.map(m => ({ ...m, enabled: edits.get(m.id) ?? m.enabled }));
    renderMods();
    updateKPIs();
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
          launchReady = true;
          if (cancelRequested) throw new Error('启动流程已取消');
        }
        // A launch can have awaited begin_launch since this snapshot was taken.
        config.appUpdateChannel = state.appUpdateChannel;
        await tauri.call('save_config', { config });
        if (snapshot === revision) markDirty(false);
        if (event === 'saveConfig') {
          showSnackbar('配置已保存');
        } else {
          await tauri.call('launch', { request: payload });
          launchReserved = false;
        }
        return true;
      }
      if (event === 'stopLaunch') {
        await tauri.call('stop_launch');
        return true;
      }
      if (event === 'checkUpdate') return await updatePlayer(payload);
      if (event === 'clearHistory') {
        await tauri.call('clear_history');
        state.recentGames = [];
        renderRecentGames();
        showSnackbar('已清空本地游玩记录');
        return true;
      }
      if (event === 'scanCache') {
        state.cacheItems = await tauri.call('scan_cache') || [];
        renderCacheItems();
        updateKPIs();
        showSnackbar('缓存目录扫描完成');
        return state.cacheItems;
      }
      if (event === 'cleanCache') {
        if (!payload.length) { showSnackbar('请先选择要清理的缓存', 'alert'); return []; }
        if (!await confirmAction(`将删除以下目录中的文件，无法撤销：\n${payload.map(c => c.path).join('\n')}`)) return;
        state.cacheItems = await tauri.call('clean_cache', { ids: payload.map(c => c.id) }) || [];
        renderCacheItems();
        updateKPIs();
        void storage.refresh();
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
      if (event === 'checkUpdate' && updatingPlayer) {
        return finishPlayerUpdate({ channel: payload, message: error?.message || String(error) }, false);
      }
      if (event === 'stopLaunch') {
        splash.cancelFailed(error?.message || error);
        return null;
      }
      if (event === 'launch') {
        if (launchReserved) await tauri.call('abort_launch').catch(() => {});
        finishLaunch({ mode: payload?.mode, error: error?.message || String(error) });
      } else {
        showSnackbar(error?.message || String(error), 'alert');
      }
      return null;
    }
  }

  function applyBackendSnapshot(backend) {
    if (!backend) return;
    const savedContrast = state.contrast;
    const savedPins = state.pinnedPlaces;
    if (backend.config) state = hydrateState(backend.config);
    state.contrast = savedContrast;
    state.pinnedPlaces = savedPins;
    state.recentGames = Array.isArray(backend.recentGames) ? backend.recentGames : state.recentGames;
    state.mods = Array.isArray(backend.mods) ? backend.mods : state.mods;
    state.cacheItems = Array.isArray(backend.cacheItems) ? backend.cacheItems : state.cacheItems;
    state.desktopReady = true;
    state.capabilities = backend.capabilities || null;
    state.playerAllowedFlags = Array.isArray(backend.playerAllowedFlags) && backend.playerAllowedFlags.length
      ? backend.playerAllowedFlags
      : [...FALLBACK_ALLOWED_FLAGS];
    state.playerAllowlistUpdatedAt = backend.playerAllowlistUpdatedAt || null;
    loadDisplayInfo();
    initRender();
  }

  function applyIntegrationCapabilities() {
    for (const id of ['swActivityTracking', 'swServerLocation', 'swDiscordRpc', 'swDiscordJoin', 'swMultiInstance']) {
      const control = document.getElementById(id);
      if (control) {
        control.disabled = false;
        control.removeAttribute('title');
      }
    }
  }

  function applyEngineCapabilities() {
    const allowed = new Set(state.playerAllowedFlags || []);
    const allowlistDate = state.playerAllowlistUpdatedAt
      ? new Date(state.playerAllowlistUpdatedAt).toLocaleDateString()
      : '本机允许列表';
    document.getElementById('engineAllowlistStatus').textContent =
      `Player FastFlags 允许列表：${allowed.size} 项（${allowlistDate}）。Flowstrap 会尝试写入所有格式有效的设置，客户端可能忽略列表外的项。`;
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
      if (!Object.hasOwn(next, key) || value === undefined) continue;
      if (key === 'customFont') next.customFont = fontMetadata(value);
      else if (next[key] && typeof next[key] === 'object' && value && typeof value === 'object' && !Array.isArray(value)) {
        next[key] = { ...next[key], ...value };
      } else next[key] = value;
    }
    if (!Object.hasOwn(APP_CHANNELS, next.appUpdateChannel)) throw new Error('启动器更新频道无效');
    if (!['fixed', 'time'].includes(next.theme.colorMode)) next.theme.colorMode = 'fixed';
    if (!config?.fontScope && ['Inter', 'Noto Sans SC', 'JetBrains Mono'].includes(next.font)) next.fontScope = 'builder';
    if (!['all', 'builder'].includes(next.fontScope) || (next.font === 'Custom' && !next.customFont)) throw new Error('游戏字体设置不完整');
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
    if (/Render|Graphics|MSAA|Texture|FRM|Shadow|Grass|Voxel|CSG|Sky/i.test(name)) return 'render';
    if (/UI|Fullscreen|Motion|DPI/i.test(name)) return 'ui';
    if (/Http|Network|Replication/i.test(name)) return 'network';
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
    if (!el) return;
    el.checked = Boolean(value);
    if (!customElements.get('m3e-switch')) el.toggleAttribute('checked', el.checked);
  }

  function showSnackbar(text, iconName = 'checkCircle') {
    const bar = document.getElementById('snackbar');
    document.getElementById('snackbarText').textContent = text;
    document.getElementById('snackbarIcon').innerHTML = svgIcon(iconName);
    bar.classList.add('show');
    clearTimeout(snackTimer);
    snackTimer = setTimeout(() => bar.classList.remove('show'), iconName === 'alert' ? 6000 : 3000);
  }

  function markDirty(dirty = true) {
    if (dirty) revision++;
    state.dirty = dirty;
    document.getElementById('dirtyPill').classList.toggle('show', dirty);
  }

  function activeThemeColor() {
    return state.theme.colorMode === 'time' ? getTimeColor().hex : state.theme.color;
  }

  function renderTimePalette(date = new Date(), palette = getTimeColor(date)) {
    const period = TIME_PERIODS.find(item => item.id === palette.period) || timePeriodAt(date);
    document.getElementById('timeColorName').textContent = `${period.name} · ${period.range}`;
    document.getElementById('timeColorClock').textContent = localClock(date);
    document.getElementById('timeColorSeed').textContent = palette.name;
    document.getElementById('timeColorHex').textContent = palette.hex.toUpperCase();
    const shape = document.getElementById('timeColorShape');
    shape.name = period.shape;
    shape.style.setProperty('--m3e-shape-container-color', palette.hex);
    shape.style.setProperty('--m3e-shape-size', '44px');
    document.getElementById('timePeriodStrip').replaceChildren(...TIME_PERIODS.map(item => {
      const label = document.createElement('span');
      const active = item.id === period.id;
      label.classList.toggle('is-active', active);
      if (active) label.setAttribute('aria-current', 'time');
      label.style.setProperty('--period-color', active ? palette.hex : item.colors[0][1]);
      label.textContent = item.name;
      label.title = item.range;
      return label;
    }));
  }

  function renderSeedMode(date = new Date()) {
    const timed = state.theme.colorMode === 'time';
    document.getElementById('timePalette').hidden = !timed;
    document.getElementById('seedSwatches').hidden = timed;
    document.getElementById('activeSeedBar').hidden = timed;
    selectSeedMode(timed ? 'time' : 'fixed');
    if (timed) renderTimePalette(date);
  }

  function checkTimePalette() {
    if (state.theme.colorMode !== 'time') return;
    const date = new Date();
    const color = getTimeColor(date).hex;
    renderTimePalette(date);
    if (document.getElementById('appTheme').getAttribute('color')?.toUpperCase() !== color.toUpperCase()) applyTheme();
  }

  function updateMonetHexes() {
    requestAnimationFrame(() => {
      document.querySelectorAll('#monetStrip .monet-cell').forEach(cell => {
        const hex = window.FlowstrapMonet.readComputedHex(cell);
        const out = cell.querySelector('.monet-hex');
        if (out && hex) out.textContent = hex;
      });
    });
  }

  function applyTheme() {
    const themeEl = document.getElementById('appTheme');
    const seedColor = activeThemeColor();
    themeEl.setAttribute('color', seedColor);
    themeEl.setAttribute('scheme', state.theme.scheme);
    themeEl.setAttribute('variant', state.theme.variant);
    themeEl.setAttribute('contrast', state.contrast || 'standard');
    themeEl.setAttribute('motion', state.theme.expressiveMotion ? 'expressive' : 'standard');

    window.FlowstrapMonet.apply(seedColor, state.theme.scheme, state.theme.variant);
    renderAppBanners();
    overlay.sync();

    const isLight = state.theme.scheme === 'light';
    const quickIcon = document.getElementById('quickThemeIcon');
    quickIcon.dataset.ico = isLight ? 'moon' : 'sun';
    quickIcon.innerHTML = svgIcon(quickIcon.dataset.ico);
    document.getElementById('quickThemeBtn').setAttribute('aria-label', isLight ? '切换到深色' : '切换到浅色');
    document.getElementById('customSeedPicker').value = state.theme.color;
    renderSeedMode();
    selectSegment('variantChips', segment => segment.dataset.variant === state.theme.variant);
    document.querySelector('.ap-tile-motion').classList.toggle('is-enabled', state.theme.expressiveMotion);
    setSwitchState(document.getElementById('swExpressiveMotion'), state.theme.expressiveMotion);

    selectSegment('schemeChips', segment => segment.dataset.scheme === state.theme.scheme);
    selectSegment('contrastChips', segment => segment.dataset.contrast === state.contrast);
    const selLanguage = document.getElementById('selLanguage');
    if (selLanguage) selLanguage.value = getLocalePref();
    let matchedPreset = null;
    document.querySelectorAll('#seedSwatches .swatch-tile').forEach(btn => {
      const match = btn.dataset.color.toLowerCase() === state.theme.color.toLowerCase();
      if (match) matchedPreset = btn;
      btn.classList.toggle('active', match);
      btn.innerHTML = match ? `<span class="ico sm">${svgIcon('check')}</span>` : '';
    });
    document.getElementById('activeSeedDot').style.backgroundColor = state.theme.color;
    document.getElementById('activeSeedName').textContent = matchedPreset?.title || '自定义种子色';
    document.getElementById('activeSeedHex').textContent = state.theme.color.toUpperCase();
    const pickerWrap = document.querySelector('#seedSwatches .swatch-picker-wrap');
    if (pickerWrap) {
      pickerWrap.classList.toggle('active', !matchedPreset);
      pickerWrap.style.background = matchedPreset ? '' : state.theme.color;
    }

    splash.style(state.theme.splashStyle);
    selectSegment('splashStyleChips', segment => segment.dataset.style === state.theme.splashStyle);
    updateMonetHexes();
  }

  async function openOfficialLink(key) {
    const url = OFFICIAL_LINKS[key];
    if (!url) return;
    if (isTauri) {
      try {
        await invoke('open_official_link', { key });
      } catch (error) {
        showSnackbar(`打开链接失败：${error}`, 'alert');
      }
      return;
    }
    window.open(url, '_blank', 'noopener,noreferrer');
  }

  async function loadCredits() {
    const status = document.getElementById('creditsStatus');
    const names = document.getElementById('creditsNames');
    const refresh = document.getElementById('refreshCredits');
    if (refresh.disabled) return;
    refresh.disabled = true;
    status.textContent = '正在获取名单…';
    const shapes = ['7-sided-cookie', '4-leaf-clover', '8-leaf-clover'];
    try {
      const raw = isTauri ? await invoke('list_supporters') : [];
      const entries = (Array.isArray(raw) ? raw : []).map(entry => (
        typeof entry === 'string'
          ? { name: entry, robloxUsername: '', avatarDataUrl: '' }
          : {
              name: typeof entry?.name === 'string' ? entry.name : '',
              robloxUsername: typeof entry?.robloxUsername === 'string' ? entry.robloxUsername : '',
              avatarDataUrl: typeof entry?.avatarDataUrl === 'string' && /^data:image\/(?:png|webp);base64,[A-Za-z0-9+/=]+$/.test(entry.avatarDataUrl) ? entry.avatarDataUrl : ''
            }
      )).filter(entry => entry.name.trim());
      names.replaceChildren(...entries.map((entry, index) => {
        const item = document.createElement('li');
        const avatar = document.createElement('m3e-shape');
        avatar.className = 'credits-avatar';
        avatar.setAttribute('name', shapes[index % shapes.length]);
        avatar.setAttribute('aria-hidden', 'true');
        const trimmed = entry.name.trim();
        avatar.dataset.initial = Array.from(trimmed)[0] || 'F';
        if (entry.avatarDataUrl) {
          item.classList.add('has-avatar');
          avatar.classList.add('has-avatar');
          const img = document.createElement('img');
          img.src = entry.avatarDataUrl;
          img.alt = '';
          img.width = 44;
          img.height = 44;
          avatar.append(img);
        }
        const label = document.createElement('span');
        label.textContent = entry.name;
        label.dir = 'auto';
        if (entry.robloxUsername) {
          const meta = document.createElement('div');
          meta.className = 'credits-meta';
          const handle = document.createElement('small');
          handle.className = 'credits-handle';
          handle.textContent = `@${entry.robloxUsername}`;
          meta.append(label, handle);
          item.append(avatar, meta);
        } else {
          item.append(avatar, label);
        }
        return item;
      }));
      status.textContent = entries.length ? `共 ${entries.length} 位公开署名的支持者，感谢一路同行。` : '目前还没有公开署名。';
    } catch (error) {
      if (error === 'unconfigured') names.replaceChildren();
      status.textContent = error === 'unconfigured' ? '鸣谢名单尚未开放。' : '暂时无法获取名单，请稍后重试。';
    } finally {
      refresh.disabled = false;
    }
  }

  function switchPage(pageId) {
    if (!PAGE_TITLES[pageId]) return;
    if (pageId !== state.activePage) document.querySelector('.scroll-area').scrollTop = 0;
    state.activePage = pageId;
    if (pageId === 'mods') catalog.enter();
    if (pageId === 'accounts') accounts.enter();
    document.getElementById('topBarTitle').textContent = PAGE_TITLES[pageId];
    document.querySelectorAll('.page-view').forEach(v => v.classList.toggle('active', v.id === 'page-' + pageId));
    document.querySelectorAll('#desktopNav .rail-item, #mobileNav .mobile-btn').forEach(b => {
      const active = b.dataset.page === (pageId === 'credits' ? 'about' : pageId);
      b.classList.toggle('active', active);
      if (active) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    });
    if (pageId === 'credits') void loadCredits();
    if (pageId === 'deployment' && state.desktopReady) void storage.refresh();
  }

  function upsertFastFlag(name, value, category) {
    const existing = state.fastFlags.find(f => f.name === name);
    if (existing) { existing.value = String(value); delete existing.original; }
    else state.fastFlags.unshift({ id: 'ff-' + Date.now() + Math.random().toString(16).slice(2, 5), name, value: String(value), category });
  }

  function removeFastFlags(names) {
    const set = new Set(names);
    state.fastFlags = state.fastFlags.filter(f => !set.has(f.name));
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
  const dpiScaleKey = 'DFFlagDisableDPIScale';
  const grassKeys = ['FIntFRMMaxGrassDistance', 'FIntFRMMinGrassDistance', 'FIntGrassMovementReducedMotionFactor'];
  const graySkyKey = 'FFlagDebugSkyGray';

  function syncEngineToFlags(key) {
    const groups = {
      renderer: Object.values(rendererFlags),
      lighting: Object.values(lightingFlags),
      texture: textureKeys,
      msaa: [msaaKey],
      disableShadows: [shadowIntensityKey],
      disableAltEnter: [altEnterKey]
    };
    if (!groups[key]) return;
    removeFastFlags(groups[key]);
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

  function syncRendererWarning(flags) {
    const warn = document.getElementById('vulkanWarning');
    if (!warn) return;
    const flagMap = flags || buildFlagsJson();
    const rawVulkan = String(flagMap?.FFlagDebugGraphicsPreferVulkan).toLowerCase() === 'true';
    warn.hidden = !(state.engine.renderer === 'Vulkan' || rawVulkan);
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

    setSwitchState(document.getElementById('swDisableDpi'), yes(dpiScaleKey));
    setSwitchState(document.getElementById('swReduceGrass'), String(flags.FIntFRMMaxGrassDistance) === '0');
    setSwitchState(document.getElementById('swGraySky'), yes(graySkyKey));

    syncQuickFlagChips(flags);
    syncControls();
    syncRendererWarning(flags);
    if (state.desktopReady) applyEngineCapabilities();
  }

  function syncQuickFlagChips(flags) {
    document.querySelectorAll('#quickFlagChips m3e-filter-chip').forEach(chip => {
      const name = chip.dataset.quickFlag;
      const expected = String(chip.dataset.quickVal).toLowerCase();
      const current = flags[name];
      chip.selected = current !== undefined && String(current).toLowerCase() === expected;
    });
  }

  function applyEnginePreset(presetId) {
    if (presetId === 'balanced') {
      state.engine.fps = 0;
      state.engine.resolutionMode = 'default';
      state.engine.renderer = 'Automatic';
      state.engine.lighting = 'Game';
      state.engine.texture = 'Auto';
      state.engine.msaa = 'Auto';
      state.engine.disableShadows = false;
      state.engine.disableAltEnter = false;
      ['renderer', 'lighting', 'texture', 'msaa', 'disableShadows', 'disableAltEnter'].forEach(syncEngineToFlags);
      removeFastFlags([dpiScaleKey, graySkyKey, ...grassKeys]);
      showSnackbar('已应用「默认均衡」方案');
    } else if (presetId === 'lowend') {
      state.engine.fps = 120;
      state.engine.renderer = 'Direct3D 11';
      state.engine.lighting = 'Game';
      state.engine.texture = '1';
      state.engine.msaa = '1';
      state.engine.disableShadows = true;
      state.engine.disableAltEnter = false;
      ['renderer', 'lighting', 'texture', 'msaa', 'disableShadows', 'disableAltEnter'].forEach(syncEngineToFlags);
      upsertFastFlag('FIntFRMMaxGrassDistance', '0', 'render');
      upsertFastFlag('FIntFRMMinGrassDistance', '0', 'render');
      upsertFastFlag('FIntGrassMovementReducedMotionFactor', '0', 'render');
      removeFastFlags([dpiScaleKey, graySkyKey]);
      showSnackbar('已应用「低配流畅」方案');
    } else if (presetId === 'competitive') {
      state.engine.fps = 240;
      state.engine.renderer = 'Direct3D 11';
      state.engine.lighting = 'Game';
      state.engine.texture = 'Auto';
      state.engine.msaa = '1';
      state.engine.disableShadows = false;
      state.engine.disableAltEnter = true;
      ['renderer', 'lighting', 'texture', 'msaa', 'disableShadows', 'disableAltEnter'].forEach(syncEngineToFlags);
      upsertFastFlag(dpiScaleKey, 'True', 'ui');
      upsertFastFlag(graySkyKey, 'True', 'render');
      removeFastFlags(grassKeys);
      showSnackbar('已应用「高帧竞技」方案');
    } else if (presetId === 'quality') {
      state.engine.fps = 144;
      state.engine.renderer = 'Direct3D 11';
      state.engine.lighting = 'Future';
      state.engine.texture = '3';
      state.engine.msaa = '4';
      state.engine.disableShadows = false;
      state.engine.disableAltEnter = false;
      ['renderer', 'lighting', 'texture', 'msaa', 'disableShadows', 'disableAltEnter'].forEach(syncEngineToFlags);
      upsertFastFlag(dpiScaleKey, 'True', 'ui');
      removeFastFlags([graySkyKey, ...grassKeys]);
      showSnackbar('已应用「高清画质」方案');
    }

    document.querySelectorAll('#enginePresetGrid .preset-tile').forEach(tile => {
      tile.classList.toggle('active', tile.dataset.enginePreset === presetId);
    });
    flagsEdited();
  }

  function flagsEdited() {
    syncFlagsToEngine();
    renderFastFlags();
    updateKPIs();
    markDirty(true);
  }

  function parsePlaceInput(raw) {
    const trimmed = String(raw || '').trim();
    if (!trimmed) return null;
    if (/^[1-9][0-9]{0,19}$/.test(trimmed)) return { id: trimmed, label: `Place ${trimmed}` };
    const urlMatch = trimmed.match(/roblox\.com\/(?:[a-z]{2}\/)?games\/([1-9][0-9]{0,19})(?:\/([^/?#]+))?/i);
    if (urlMatch) {
      const id = urlMatch[1];
      const slug = urlMatch[2] ? decodeURIComponent(urlMatch[2]).replace(/-/g, ' ') : `Place ${id}`;
      return { id, label: slug.slice(0, 32) };
    }
    const placeParam = trimmed.match(/placeId=([1-9][0-9]{0,19})/i);
    if (placeParam) return { id: placeParam[1], label: `Place ${placeParam[1]}` };
    return null;
  }

  function savePinnedPlaces() {
    try { localStorage.setItem('flowstrap_pinned_places_v1', JSON.stringify(state.pinnedPlaces)); } catch (_) {}
  }

  function renderPinnedPlaces() {
    const row = document.getElementById('pinnedPlacesRow');
    if (!row) return;
    if (!state.pinnedPlaces.length) {
      row.innerHTML = '';
      return;
    }
    row.innerHTML = state.pinnedPlaces.map(p => `
      <span class="pinned-chip">
        <button class="pinned-chip-launch" type="button" data-pin-launch="${escapeHTML(p.id)}">
          <span class="ico sm">${svgIcon('gamepad')}</span>
          <span>${escapeHTML(p.label)}</span>
        </button>
        <button class="pinned-chip-remove" type="button" data-pin-remove="${escapeHTML(p.id)}" aria-label="移除收藏">
          <span class="ico sm">${svgIcon('close')}</span>
        </button>
      </span>
    `).join('');
    row.querySelectorAll('[data-pin-launch]').forEach(btn => {
      btn.addEventListener('click', () => triggerLaunch('player', { gameId: btn.dataset.pinLaunch }));
    });
    row.querySelectorAll('[data-pin-remove]').forEach(btn => {
      btn.addEventListener('click', () => {
        state.pinnedPlaces = state.pinnedPlaces.filter(p => p.id !== btn.dataset.pinRemove);
        savePinnedPlaces();
        renderPinnedPlaces();
      });
    });
  }

  function clearUpdateInfo() {
    if (state.lastUpdateInfo?.message === document.getElementById('snackbarText').textContent) {
      document.getElementById('snackbar').classList.remove('show');
    }
    state.lastUpdateInfo = null;
  }

  function selectedInstallation() {
    const installations = clientStatus.installations ?? state.capabilities?.installations;
    return installations?.[state.deployment.channel];
  }

  function renderDeploymentStatus() {
    const channel = state.deployment.channel;
    const desc = document.getElementById('channelDescText');
    if (desc) desc.textContent = CHANNEL_DESCRIPTIONS[channel] || 'Roblox 客户端部署分支';

    const pill = document.getElementById('installStatusPill');
    const heroBadge = document.getElementById('heroInstallBadge');
    const heroChannel = document.getElementById('heroChannelBadge');
    if (heroChannel) heroChannel.textContent = `${channel} 分支`;

    const installation = selectedInstallation();
    const status = { installed: 'Player 已安装', missing: 'Player 未安装', damaged: 'Player 文件损坏', unavailable: '安装目录不可用' };
    const player = status[installation?.player] || (isTauri ? '正在检测客户端' : '网页预览模式');
    const studio = installation?.studio === 'installed' ? ' · Studio 已安装' :
      installation?.studio === 'damaged' ? ' · Studio 待修复' : '';
    if (pill) pill.textContent = player;
    if (heroBadge) heroBadge.textContent = player + studio;

    const updateLine = document.getElementById('updateStatusLine');
    const last = state.lastUpdateInfo?.channel === channel ? state.lastUpdateInfo.message : null;
    if (updateLine) updateLine.textContent = last || (installation?.player === 'damaged'
      ? '检查更新时会自动修复客户端并验证数字签名。'
      : '检查后自动安装或更新，不会启动游戏。');
  }

  function validateDiscordAppIdUI() {
    const input = document.getElementById('discordAppId');
    const hint = document.getElementById('discordAppIdHint');
    if (!input || !hint) return;
    const val = input.value.trim();
    input.required = state.integrations.discordRpc;
    const valid = /^[1-9][0-9]{15,19}$/.test(val) && BigInt(val) <= 18446744073709551615n;
    const invalid = val ? !valid : input.required;
    input.setAttribute('aria-invalid', String(invalid));
    hint.classList.toggle('is-error', invalid);
    hint.classList.toggle('is-ok', valid);
    if (!val) {
      hint.textContent = input.required
        ? '已开启 Discord Rich Presence，请填写 16–20 位纯数字 Application ID。'
        : '填写自己应用的 16–20 位纯数字 ID，不需要令牌或密钥。';
    } else {
      hint.textContent = valid
        ? 'ID 格式有效。若 Discord 仍显示原应用名，请使用专门为启动器创建的应用 ID。'
        : '请输入有效的 16–20 位 Discord 应用 ID，不能以 0 开头。';
    }
  }

  function renderJoinStatus() {
    const enabled = state.integrations.discordJoin && state.integrations.discordRpc && state.integrations.activityTracking;
    document.getElementById('discordJoinStatus').hidden = !enabled;
    if (!enabled) joinStatus = null;
    const status = joinStatus?.status;
    const messages = {
      restricted: '已识别为私人或预留服务器，不分享加入链接。',
      offline: 'Discord 未连接，仍可手动复制当前服务器链接。',
      pending: '已获取加入链接，等待 Discord 接收活动。',
      accepted: 'Discord 已接收带加入链接的活动。请让好友在你的完整资料卡中查看。',
      rejected: 'Discord 未接受加入按钮，可手动复制当前服务器链接。'
    };
    document.getElementById('discordJoinMessage').textContent = messages[status] ||
      (document.getElementById('discordAppId').getAttribute('aria-invalid') === 'true'
        ? '请先填写有效的 Discord Application ID。' : '等待加入公开服务器');
    document.getElementById('copyJoinLinkBtn').hidden = !enabled || !joinStatus?.url;
  }

  function formatFpsBadge(fps) {
    if (fps === 0) return '默认';
    if (fps === 9999) return '无限制 (9999)';
    return `${fps} FPS`;
  }

  function updateKPIs() {
    document.getElementById('kpiFps').textContent = state.engine.fps === 0 ? '默认' : state.engine.fps === 9999 ? '无限制' : String(state.engine.fps);
    document.getElementById('kpiRenderer').textContent = state.engine.renderer === 'Automatic' ? '自动渲染' : state.engine.renderer;
    const heroFps = state.engine.fps === 0 ? '默认帧率' : state.engine.fps === 9999 ? '无限制帧率' : `${state.engine.fps} FPS`;
    document.getElementById('heroSubLine').textContent = `${state.deployment.channel} 渠道 · ${heroFps} · ${state.engine.renderer === 'Automatic' ? '自动渲染' : state.engine.renderer}`;
    document.getElementById('kpiFlags').textContent = String(state.fastFlags.length);
    document.getElementById('badgeFlags').textContent = String(state.fastFlags.length);

    const allowedSet = new Set(state.playerAllowedFlags || []);
    const allowedCount = state.fastFlags.filter(f => allowedSet.has(f.name)).length;
    document.getElementById('kpiFlagsSub').textContent = state.fastFlags.length
      ? `${allowedCount} 项在允许列表内`
      : '已配置项';

    const enabledMods = state.mods.filter(m => m.enabled).length;
    document.getElementById('kpiMods').textContent = String(enabledMods);
    document.getElementById('badgeMods').textContent = String(enabledMods);
    const font = document.getElementById('kpiFont');
    font.textContent = font.title = fontLabel(state);

    document.getElementById('badgeIntegrations').textContent = String(Object.values(state.integrations).filter(v => v === true).length);

    const selectedCache = state.cacheItems.reduce((s, c) => s + (c.selected ? Number(c.sizeMB ?? c.sizeMb ?? 0) : 0), 0);
    const totalCache = state.cacheItems.reduce((s, c) => s + Number(c.sizeMB ?? c.sizeMb ?? 0), 0);
    document.getElementById('kpiCache').textContent = String(Number(totalCache.toFixed(1)));
    document.getElementById('cacheTotalText').textContent = `${Number(selectedCache.toFixed(1))} MB`;

    if (state.desktopReady !== false) {
      const clientLabel = clientStatus.studioRunning ? 'Studio 运行中' : clientStatus.playerRunning ? 'Player 运行中' : '';
      const status = activityLabel || clientLabel || (updatingPlayer ? '更新中' : launching ? '启动中' : isTauri ? (state.desktopReady ? '就绪' : '正在连接') : '网页预览');
      const pill = document.getElementById('topChannelText');
      pill.textContent = `${state.deployment.channel}（${status}）`;
      pill.title = pill.textContent;
      document.getElementById('heroTitle').textContent = updatingPlayer ? '正在更新 Player' : launching ? '正在启动' : activityLabel ? '正在游玩' : clientStatus.studioRunning ? 'Roblox Studio 运行中' : clientStatus.playerRunning ? 'Roblox 正在运行' : state.desktopReady ? 'Flowstrap 已就绪' : 'Flowstrap';
    }
    document.querySelector('#splashPreviewBox .launch-sub').textContent = `更新渠道 · ${state.deployment.channel}`;
    renderDeploymentStatus();
  }

  // Only fetch visible history rows. A title/region update can rebuild the list
  // while a request is pending, so share it by place ID, never by row index.
  const recentIcons = new Map();
  const recentIconObserver = isTauri && new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting || !target.isConnected) continue;
      recentIconObserver.unobserve(target);
      const placeId = target.dataset.place;
      if (!recentIcons.has(placeId)) {
        recentIcons.set(placeId, invoke('recent_game_icon', { placeId }).catch(() => null));
      }
      const request = recentIcons.get(placeId);
      request.then(src => {
        if (!target.isConnected || recentIcons.get(placeId) !== request) return;
        if (!src?.startsWith('data:image/png;base64,')) {
          recentIcons.delete(placeId);
          return;
        }
        const img = new Image(48, 48);
        img.alt = '';
        img.draggable = false;
        img.decoding = 'async';
        img.onload = () => target.replaceChildren(img);
        img.onerror = () => { if (recentIcons.get(placeId) === request) recentIcons.delete(placeId); };
        img.src = src;
      });
    }
  });

  function renderRecentGames() {
    const el = document.getElementById('recentGamesList');
    if (isTauri) recentIconObserver.disconnect();
    const places = new Set(state.recentGames.map(g => String(g.id)));
    for (const id of recentIcons.keys()) if (!places.has(id)) recentIcons.delete(id);
    if (!state.recentGames.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">暂无游玩记录</div><div class="item-desc">在「集成」中开启活动追踪后，新加入的体验会自动记录在这里，随时一键重进。</div></div>`;
      return;
    }
    el.innerHTML = state.recentGames.map(g => `
      <div class="m3e-list-item">
        <div style="display: flex; align-items: center; gap: 16px; min-width: 0;">
          <div class="game-avatar" aria-hidden="true" data-place="${escapeHTML(g.id || '')}"><span class="ico">${svgIcon('gamepad')}</span></div>
          <div class="item-copy">
            <div class="item-title">${escapeHTML(g.title)}</div>
            <div class="item-desc">${escapeHTML([g.region, Number.isNaN(Date.parse(g.time)) ? g.time : new Date(g.time).toLocaleString()].filter(Boolean).join(' · '))}</div>
          </div>
        </div>
        <m3e-button variant="tonal" data-join-game="${escapeHTML(g.id || g.title)}" aria-label="加入 ${escapeHTML(g.title)}">加入</m3e-button>
      </div>
    `).join('');
    if (isTauri) el.querySelectorAll('.game-avatar').forEach(avatar => {
      if (/^[1-9]\d{0,19}$/.test(avatar.dataset.place)) recentIconObserver.observe(avatar);
    });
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
          <m3e-switch icons="selected" aria-label="${escapeHTML(app.name)}" data-toggle-app="${escapeHTML(app.id)}" ${app.enabled ? 'checked' : ''}></m3e-switch>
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
        renderCustomApps();
        markDirty(true);
        showSnackbar('已删除集成', 'trash');
      });
    });
  }

  function populateAllowlistDatalist() {
    const dl = document.getElementById('allowlistDatalist');
    if (!dl) return;
    dl.innerHTML = (state.playerAllowedFlags || FALLBACK_ALLOWED_FLAGS)
      .map(name => `<option value="${escapeHTML(name)}"></option>`)
      .join('');
  }

  function renderFastFlags() {
    const el = document.getElementById('ffListBody');
    const allowed = new Set(state.playerAllowedFlags || FALLBACK_ALLOWED_FLAGS);
    const clearBtn = document.getElementById('clearAllFlagsBtn');
    if (clearBtn) clearBtn.disabled = state.fastFlags.length === 0;

    document.getElementById('flagSummary').textContent = state.desktopReady
      ? `Player 与 Studio 都会尝试写入 ${state.fastFlags.length} 项格式有效的设置。名单外或已失效的项目可能被 Roblox 忽略。`
      : `当前已配置 ${state.fastFlags.length} 项 FastFlags；「官方允许列表内」标签表示该项受 Roblox Player 允许列表支持。`;

    const q = state.ffSearch.trim().toLowerCase();
    const cat = state.ffCategory;
    const filtered = state.fastFlags.filter(f =>
      (cat === 'all' || f.category === cat) &&
      (!q || f.name.toLowerCase().includes(q) || String(f.value).toLowerCase().includes(q))
    );
    if (!filtered.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">暂无匹配的 FastFlags</div><div class="item-desc">可点击上方常用开关一键启用、导入 JSON 文件，或在「引擎」页选择一键性能方案。</div></div>`;
      return;
    }
    el.innerHTML = filtered.map(f => {
      const inList = allowed.has(f.name);
      return `
      <div class="m3e-list-item">
        <div class="item-copy">
          <div class="item-title" style="font-family: var(--font-mono); font-size: 14px; word-break: break-all;">${escapeHTML(f.name)}</div>
          <span class="flag-badge ${inList ? 'allowed' : 'warn'}">${inList ? '官方允许列表内' : '允许列表外 · 客户端可能忽略'}</span>
        </div>
        <div style="display: flex; align-items: center; gap: 10px;">
          <input class="ff-val-input" aria-label="${escapeHTML(f.name)}" data-edit-flag="${escapeHTML(f.id)}" value="${escapeHTML(f.value)}" />
          <m3e-icon-button data-del-flag="${escapeHTML(f.id)}" aria-label="删除 Flag">
            <span class="ico sm">${svgIcon('trash')}</span>
          </m3e-icon-button>
        </div>
      </div>`;
    }).join('');
    el.querySelectorAll('[data-edit-flag]').forEach(inp => {
      inp.addEventListener('change', () => {
        const flag = state.fastFlags.find(f => f.id === inp.dataset.editFlag);
        if (!flag) return;
        if (new TextEncoder().encode(inp.value).length > 1024) {
          inp.value = flag.value;
          showSnackbar('Flag 值不能超过 1024 字节', 'alert');
          return;
        }
        flag.value = inp.value;
        delete flag.original;
        syncFlagsToEngine();
        updateKPIs();
        markDirty(true);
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
    const searchBar = document.getElementById('modsSearchBar');
    catalog.render();
    if (searchBar) searchBar.hidden = state.mods.length < 2 && !state.modsSearch;

    const q = state.modsSearch.trim().toLowerCase();
    const visibleMods = state.mods.filter(m =>
      !q || m.name.toLowerCase().includes(q) || (m.desc || '').toLowerCase().includes(q)
    );

    if (!state.mods.length) {
      grid.classList.remove('two-col');
      grid.innerHTML = `<div class="empty-block"><div class="item-title">暂无资源包</div><div class="item-desc">点击「导入文件夹」选择包含 content 或 shaders 子目录的资源包，或放入 Mods 目录后重新扫描。</div></div>`;
    } else if (!visibleMods.length) {
      grid.classList.remove('two-col');
      grid.innerHTML = `<div class="empty-block"><div class="item-title">没有找到匹配的资源包</div><div class="item-desc">试试清空搜索关键词</div></div>`;
    } else {
      grid.classList.add('two-col');
      grid.innerHTML = visibleMods.map(mod => `
        <div class="mod-card ${mod.enabled ? 'enabled' : ''}">
          <div style="display: flex; align-items: flex-start; justify-content: space-between; gap: 14px;">
            <div class="item-copy">
              <div class="item-title">${escapeHTML(mod.name)}</div>
              <div class="item-desc">${escapeHTML(mod.desc || '')}</div>
            </div>
            <m3e-switch icons="selected" aria-label="${escapeHTML(mod.name)}" data-toggle-mod="${escapeHTML(mod.id)}" ${mod.enabled ? 'checked' : ''}></m3e-switch>
          </div>
          <div class="mod-meta">
            <span>${escapeHTML(mod.files || 0)} 个文件</span>
            <span>${escapeHTML(mod.size || '')}</span>
            <span>${mod.enabled ? '已启用' : '未启用'}</span>
          </div>
          ${catalog.libraryRow(mod)}
        </div>
      `).join('');
      grid.querySelectorAll('[data-toggle-mod]').forEach(sw => {
        sw.addEventListener('change', () => {
          const mod = state.mods.find(m => m.id === sw.dataset.toggleMod);
          if (mod) { mod.enabled = getSwitchState(sw); renderMods(); updateKPIs(); markDirty(true); }
        });
      });
    }
  }

  function renderCacheItems() {
    const el = document.getElementById('cacheItemsList');
    if (!state.cacheItems.length) {
      el.innerHTML = `<div class="empty-block"><div class="item-title">没有可清理的缓存</div><div class="item-desc">可在客户端运行或更新后点击「扫描缓存」检查空间占用。</div></div>`;
      return;
    }
    el.innerHTML = state.cacheItems.map(item => `
      <div class="m3e-list-item">
        <div class="item-copy">
          <div class="item-title">${escapeHTML(item.name)} · ${escapeHTML(item.sizeMB ?? item.sizeMb ?? 0)} MB</div>
          <div class="item-desc" style="font-family: var(--font-mono);">${escapeHTML(item.path)}</div>
        </div>
        <m3e-switch icons="selected" aria-label="${escapeHTML(item.name)}" data-toggle-cache="${escapeHTML(item.id)}" ${item.selected ? 'checked' : ''}></m3e-switch>
      </div>
    `).join('');
    el.querySelectorAll('[data-toggle-cache]').forEach(sw => {
      sw.addEventListener('change', () => {
        const item = state.cacheItems.find(c => c.id === sw.dataset.toggleCache);
        if (item) { item.selected = getSwitchState(sw); updateKPIs(); }
      });
    });
  }

  let cachedDisplayInfo = null;
  function loadDisplayInfo() {
    if (!isTauri) {
      cachedDisplayInfo = {
        width: Math.max(640, Math.round((window.screen?.width || 1920) * (window.devicePixelRatio || 1))),
        height: Math.max(480, Math.round((window.screen?.height || 1080) * (window.devicePixelRatio || 1))),
        refreshRate: 60,
        dpiScalePercent: Math.round((window.devicePixelRatio || 1) * 100),
        supportedModes: []
      };
      syncResolutionUI();
      return;
    }
    tauri.call('get_display_info').then(info => {
      if (info && info.width && info.height) {
        cachedDisplayInfo = info;
        syncResolutionUI();
      }
    }).catch(() => {});
  }

  function clampResolutionDim(raw, min, max, fallback) {
    const n = Math.round(Number(raw));
    if (!Number.isFinite(n)) return fallback;
    return Math.max(min, Math.min(max, n));
  }

  function syncResolutionUI() {
    const mode = ['default', 'window', 'display'].includes(state.engine.resolutionMode)
      ? state.engine.resolutionMode
      : 'default';
    const w = clampResolutionDim(state.engine.resolutionWidth, 640, 7680, 1920);
    const h = clampResolutionDim(state.engine.resolutionHeight, 480, 4320, 1080);
    state.engine.resolutionMode = mode;
    state.engine.resolutionWidth = w;
    state.engine.resolutionHeight = h;

    const readout = document.getElementById('resolutionValueReadout');
    const desc = document.getElementById('resolutionModeDesc');
    const infoLine = document.getElementById('displayInfoLine');
    const controls = document.getElementById('resolutionControls');
    const widthInput = document.getElementById('resolutionWidthInput');
    const heightInput = document.getElementById('resolutionHeightInput');

    if (readout) {
      readout.textContent = mode === 'default' ? '跟随系统' : `${w}×${h}`;
    }
    if (desc) {
      if (mode === 'window') {
        desc.textContent = '启动后自动调整并居中 Roblox 游戏窗口客户区分辨率，适合任意自定义尺寸。';
      } else if (mode === 'display') {
        desc.textContent = '启动时临时切换主显示器独占分辨率，游戏或启动器退出后自动恢复原分辨率。';
      } else {
        desc.textContent = '保持默认，不修改游戏窗口或显示器分辨率。';
      }
    }
    if (infoLine) {
      if (cachedDisplayInfo?.width && cachedDisplayInfo?.height) {
        const dpiNote = cachedDisplayInfo.dpiScalePercent > 100
          ? ` · 系统缩放 ${cachedDisplayInfo.dpiScalePercent}%（建议开启下方「关闭高分屏缩放」防发糊）`
          : '';
        infoLine.textContent = `当前主屏 ${cachedDisplayInfo.width}×${cachedDisplayInfo.height} @ ${cachedDisplayInfo.refreshRate || 60}Hz${dpiNote}`;
        infoLine.hidden = false;
      } else {
        infoLine.hidden = true;
      }
    }
    if (controls) controls.hidden = mode === 'default';
    if (widthInput && document.activeElement !== widthInput) widthInput.value = String(w);
    if (heightInput && document.activeElement !== heightInput) heightInput.value = String(h);
    selectSegment('resolutionModeGroup', seg => seg.dataset.resMode === mode);
    selectSegment('resolutionPresetChips', seg => Number(seg.dataset.resW) === w && Number(seg.dataset.resH) === h);
  }

  let syncingFpsSlider = false;
  function syncFpsSlider(fps) {
    const thumb = document.getElementById('fpsSliderThumb');
    if (thumb) {
      const sliderVal = fps === 9999 ? 360 : Math.max(0, Math.min(360, Number(fps) || 0));
      syncingFpsSlider = true;
      thumb.value = sliderVal;
      thumb.setAttribute('value', String(sliderVal));
      syncingFpsSlider = false;
    }
    document.getElementById('fpsValueReadout').textContent = formatFpsBadge(fps);
    selectSegment('fpsPresetChips', segment => Number(segment.dataset.fps) === Number(fps));
  }

  function syncControls() {
    document.getElementById('discordAppId').value = state.integrations.discordAppId;
    applyIntegrationCapabilities();
    setSwitchState(document.getElementById('swActivityTracking'), state.integrations.activityTracking);
    document.getElementById('hudTrackingGuide').hidden = state.integrations.activityTracking;
    setSwitchState(document.getElementById('swServerLocation'), state.integrations.serverLocation);
    setSwitchState(document.getElementById('swDiscordRpc'), state.integrations.discordRpc);
    setSwitchState(document.getElementById('swDiscordJoin'), state.integrations.discordJoin);
    setSwitchState(document.getElementById('swMultiInstance'), state.integrations.multiInstance);
    validateDiscordAppIdUI();
    renderJoinStatus();

    syncFpsSlider(state.engine.fps);
    syncResolutionUI();
    document.getElementById('selRenderer').value = state.engine.renderer;
    syncRendererWarning();
    document.getElementById('selLighting').value = state.engine.lighting;
    document.getElementById('selTexture').value = state.engine.texture;
    document.getElementById('selMsaa').value = state.engine.msaa;
    setSwitchState(document.getElementById('swDisableShadows'), state.engine.disableShadows);
    setSwitchState(document.getElementById('swDisableAltEnter'), state.engine.disableAltEnter);

    document.getElementById('selChannel').value = state.deployment.channel;
    setSwitchState(document.getElementById('swAutoUpdate'), state.deployment.autoUpdate);
    syncDeploymentRelayUI();
    const keepBg = document.getElementById('swKeepInBackground');
    if (keepBg) setSwitchState(keepBg, Boolean(state.keepInBackground));
    renderDeploymentStatus();
    renderCustomVersionUI();
  }

  const DEPLOY_RELAY_PRESETS = [
    'RobloxPlayerLauncher.exe',
    'RobloxStudioBeta.exe',
    'msedgewebview2.exe',
    'RobloxPlayerBeta.exe'
  ];
  const DEPLOY_RELAY_CUSTOM = '__custom__';
  const DEPLOY_RELAY_RE = /^[A-Za-z0-9._-]{1,60}\.exe$/i;

  function syncDeploymentRelayUI() {
    const selMode = document.getElementById('selDeployNetMode');
    const row = document.getElementById('deployRelayRow');
    const customRow = document.getElementById('deployRelayCustomRow');
    const selPreset = document.getElementById('selDeployRelayPreset');
    const inpCustom = document.getElementById('inpDeployRelayCustom');
    if (!selMode || !row || !customRow || !selPreset || !inpCustom) return;

    const mode = ['auto', 'relay', 'system', 'direct'].includes(state.deployment.robloxNetworkMode)
      ? state.deployment.robloxNetworkMode
      : 'auto';
    state.deployment.robloxNetworkMode = mode;
    selMode.value = mode;

    const proc = (state.deployment.relayProcessName || DEPLOY_RELAY_PRESETS[0]).trim() || DEPLOY_RELAY_PRESETS[0];
    state.deployment.relayProcessName = proc;
    const matched = DEPLOY_RELAY_PRESETS.find(item => item.toLowerCase() === proc.toLowerCase());
    if (matched) {
      selPreset.value = matched;
      if (document.activeElement !== inpCustom) inpCustom.value = '';
    } else {
      selPreset.value = DEPLOY_RELAY_CUSTOM;
      if (document.activeElement !== inpCustom) inpCustom.value = proc;
    }

    const usesRelay = mode === 'auto' || mode === 'relay';
    row.hidden = !usesRelay;
    customRow.hidden = !usesRelay || selPreset.value !== DEPLOY_RELAY_CUSTOM;
  }

  async function testDeploymentRelay() {
    const btn = document.getElementById('testDeployRelayBtn');
    const status = document.getElementById('deployRelayStatus');
    const proc = (state.deployment.relayProcessName || DEPLOY_RELAY_PRESETS[0]).trim();
    if (!DEPLOY_RELAY_RE.test(proc) || proc.includes('..')) {
      showSnackbar('转发进程名无效，需以 .exe 结尾且不能包含路径', 'alert');
      return;
    }
    if (!isTauri) {
      if (status) status.textContent = `预览模式：将按 ${proc} 建立本地转发隧道`;
      return;
    }
    if (btn) btn.disabled = true;
    if (status) status.textContent = `正在以 ${proc} 测试转发层连接…`;
    try {
      const result = await tauri.call('probe_roblox_relay', { processName: proc });
      const msg = result?.intercepted
        ? `转发层就绪（${result.processName}）：已检测到加速器回环接管`
        : `转发层就绪（${result?.processName || proc}）：未检测到回环接管（虚拟网卡类加速器仍可能正常生效）`;
      if (status) status.textContent = msg;
      showSnackbar(msg, result?.intercepted ? 'checkCircle' : 'info');
    } catch (error) {
      const msg = String(error?.message || error);
      if (status) status.textContent = `转发层启动失败：${msg}`;
      showSnackbar(msg, 'alert');
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  let versionTarget = 'player';
  let versionHistoryCache = { player: [], studio: [] };
  let downloadingCustomVersion = false;

  function pinnedKeyFor(target = versionTarget) {
    return target === 'studio' ? 'pinnedStudioVersion' : 'pinnedPlayerVersion';
  }

  function renderCustomVersionUI() {
    const selTarget = document.getElementById('selVersionTarget');
    const selVer = document.getElementById('selCustomVersion');
    const inp = document.getElementById('inpCustomVersion');
    const status = document.getElementById('customVersionStatus');
    const clearBtn = document.getElementById('clearCustomVersionBtn');
    const dlBtn = document.getElementById('downloadVersionBtn');
    if (!selTarget || !selVer || !inp || !status) return;

    const key = pinnedKeyFor(versionTarget);
    const pinned = (state.deployment[key] || '').trim();
    selTarget.value = versionTarget;
    if (document.activeElement !== inp) inp.value = pinned;

    const list = versionHistoryCache[versionTarget] || [];
    const currentOpts = [
      { value: '', label: '跟随分支最新（自动）' },
      ...list.map(item => ({
        value: item.clientVersionUpload,
        label: `${item.version} · ${item.deployedAt.split(' ')[0]}${item.installed ? '（已安装）' : ''}`
      }))
    ];
    if (pinned && !currentOpts.some(o => o.value === pinned)) {
      currentOpts.splice(1, 0, { value: pinned, label: `${pinned}（手动指定）` });
    }
    const sig = currentOpts.map(o => `${o.value}|${o.label}`).join('\n');
    if (selVer.dataset.sig !== sig) {
      selVer.dataset.sig = sig;
      selVer.querySelectorAll('m3e-option').forEach(el => el.remove());
      for (const opt of currentOpts) {
        const el = document.createElement('m3e-option');
        el.value = opt.value;
        el.textContent = opt.label;
        if (opt.value === pinned) el.selected = true;
        selVer.appendChild(el);
      }
    }
    selVer.value = pinned;

    if (!downloadingCustomVersion) {
      const targetName = versionTarget === 'studio' ? 'Roblox Studio' : 'Roblox Player';
      if (pinned) {
        const matched = list.find(i => i.clientVersionUpload === pinned);
        const label = matched ? `${matched.version}（${pinned}）` : pinned;
        status.textContent = `已为 ${targetName} 锁定版本：${label}，启动时将优先使用此版本`;
      } else {
        status.textContent = `当前 ${targetName} 跟随 ${state.deployment.channel} 分支最新；也可拉取列表或输入 version-xxxxxxxxxxxxxxxx`;
      }
    }
    if (clearBtn) clearBtn.disabled = !pinned || downloadingCustomVersion;
    if (dlBtn) dlBtn.disabled = !pinned || downloadingCustomVersion;
  }

  async function fetchRobloxVersions() {
    if (!isTauri) {
      showSnackbar('请在 Windows 桌面版中拉取历史版本', 'alert');
      return;
    }
    const btn = document.getElementById('fetchVersionsBtn');
    const status = document.getElementById('customVersionStatus');
    if (btn) btn.disabled = true;
    if (status) status.textContent = '正在从社区归档 / Roblox CDN 拉取近期历史版本…';
    try {
      const items = await tauri.call('list_roblox_versions', {
        target: versionTarget,
        channel: state.deployment.channel
      });
      versionHistoryCache[versionTarget] = Array.isArray(items) ? items : [];
      renderCustomVersionUI();
      showSnackbar(`已拉取 ${versionHistoryCache[versionTarget].length} 个历史版本`);
    } catch (error) {
      showSnackbar(`拉取版本列表失败：${error}`, 'alert');
      renderCustomVersionUI();
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  async function downloadCustomRobloxVersion() {
    if (!isTauri) {
      showSnackbar('请在 Windows 桌面版中下载 Roblox 版本', 'alert');
      return;
    }
    const inp = document.getElementById('inpCustomVersion');
    const hash = (inp?.value || '').trim().toLowerCase();
    if (!/^version-[0-9a-f]{16}$/.test(hash)) {
      showSnackbar('请输入有效的版本哈希（格式：version-xxxxxxxxxxxxxxxx）', 'alert');
      return;
    }
    const key = pinnedKeyFor(versionTarget);
    state.deployment[key] = hash;
    const matched = (versionHistoryCache[versionTarget] || []).find(i => i.clientVersionUpload === hash);
    const status = document.getElementById('customVersionStatus');
    downloadingCustomVersion = true;
    renderCustomVersionUI();
    if (status) status.textContent = `正在下载并校验 ${matched?.version || hash}…`;
    try {
      const res = await tauri.call('install_roblox_version', {
        target: versionTarget,
        channel: state.deployment.channel,
        versionHash: hash,
        versionLabel: matched?.version || null
      });
      if (res?.installations && state.capabilities) {
        state.capabilities.installations = res.installations;
      }
      if (matched) matched.installed = true;
      await runOperation('saveConfig', getConfig());
      void storage.refresh();
      showSnackbar(`已安装并锁定 ${res?.version || hash}`);
    } catch (error) {
      showSnackbar(`下载指定版本失败：${error}`, 'alert');
    } finally {
      downloadingCustomVersion = false;
      renderCustomVersionUI();
      renderDeploymentStatus();
      updateKPIs();
    }
  }

  function setLaunchProgress(data) {
    if (downloadingCustomVersion) {
      const status = document.getElementById('customVersionStatus');
      if (status && data.title) {
        const pct = typeof data.percent === 'number' ? `${data.percent}% · ` : '';
        status.textContent = `${pct}${data.title}${data.detail ? ' · ' + data.detail : ''}`;
      }
      return;
    }
    if (data.visible === false) return finishLaunch({ started: true });
    splash.progress(data);
  }

  function setLaunching(value) {
    launching = value;
    setUpdateButtonsDisabled(value);
    launchReady = false;
    cancelRequested = false;
    for (const id of ['heroLaunchBtn', 'heroSplitToggle', 'saveAndLaunchBtn', 'resetConfigBtn']) {
      document.getElementById(id).disabled = value;
    }
    updateKPIs();
  }

  async function updatePlayer(channel) {
    if (launching || splash.active) return;
    if (clientStatus.playerRunning) return showSnackbar('请先关闭 Roblox Player，再重试', 'alert');
    updatingPlayer = true;
    setLaunching(true);
    const opening = splash.begin('update');
    splash.progress({ pct: 1, title: '正在检查 Player 版本', sub: `更新渠道 · ${channel}`, logLine: `检查 Player 更新 · ${channel}` });
    await opening;
    if (cancelRequested) return finishPlayerUpdate({ channel, message: '更新已取消' }, false);
    await tauri.call('check_update', {
      channel,
      robloxNetworkMode: state.deployment.robloxNetworkMode || 'auto',
      relayProcessName: state.deployment.relayProcessName || DEPLOY_RELAY_PRESETS[0]
    });
    if (!updatingPlayer) return;
    launchReady = true;
    if (cancelRequested) void runOperation('stopLaunch');
  }

  function finishPlayerUpdate(payload, success) {
    if (!updatingPlayer) return;
    updatingPlayer = false;
    const { channel, message } = payload;
    const cancelled = !success && message === '更新已取消';
    if (channel === state.deployment.channel) {
      // The one-second disk watcher may still be reporting the old installation.
      const installation = selectedInstallation();
      if (success && installation) installation.player = 'installed';
      state.lastUpdateInfo = payload;
    }
    setLaunching(false);
    splash.finish({ success, cancelled, title: success ? 'Player 已就绪' : cancelled ? '更新已取消' : '更新失败', sub: message });
    if (success) {
      showSnackbar(message, 'checkCircle');
      void storage.refresh();
      void tauri.call('scan_cache').then(items => {
        if (items) window.FlowstrapAPI.setCacheItems(items);
      }).catch(() => {});
    }
  }

  function finishLaunch({ started, error, warnings = [], mode, demo = false }) {
    if (!launching || updatingPlayer) return;
    clearInterval(demoTimer);
    demoTimer = null;
    if (!demo && mode !== 'studio') clearUpdateInfo();
    setLaunching(false);
    const client = mode === 'studio' ? 'Roblox Studio' : 'Roblox Player';
    const cancelled = error === '启动流程已取消';
    const title = demo ? '预览完成' : started ? `${client} 已启动` : cancelled ? '启动已取消' : '启动失败';
    const sub = demo ? '未启动客户端' : started ? warnings.join('；') || '已检测到客户端进程' : error || '未能启动客户端';
    splash.finish({ success: started, cancelled, title, sub });
    if (started && !demo && isTauri) void tauri.call('scan_cache').then(items => {
      if (items) window.FlowstrapAPI.setCacheItems(items);
    }).catch(() => {});
  }

  async function runDemoLaunchPreview() {
    if (launching || splash.active) return;
    setLaunching(true);
    const opening = splash.begin('player', true);
    const steps = [
      [10, '正在检查 Roblox 版本', `更新渠道 · ${state.deployment.channel}`],
      [42, '正在校验客户端组件', '核对清单与数字签名'],
      [74, '正在应用 FastFlags 与字体', `${state.fastFlags.length} 项 FastFlags · ${fontLabel(state)}`],
      [96, '正在启动客户端', '预览不会启动游戏']
    ];
    let index = 0;
    const next = () => {
      if (index === steps.length) return finishLaunch({ started: true, demo: true });
      const [pct, title, sub] = steps[index++];
      splash.progress({ pct, title, sub, logLine: `[预览] ${pct}% · ${title} · ${sub}` });
    };
    next();
    await opening;
    if (launching) demoTimer = setInterval(next, 1600);
  }

  async function triggerLaunch(mode = 'player', extra = {}) {
    if (launching || splash.active || state.desktopReady === false) return;
    if (!isTauri && !handlers.onLaunch) {
      showSnackbar('网页仅供预览，可在启动菜单点击「预览启动窗口」体验效果', 'alert');
      return;
    }
    if (!extra.rejoinJob && (mode === 'multi' || (mode === 'player' && state.integrations.multiInstance)) &&
        !await confirmAction('客户端可能拒绝新实例或关闭已有窗口。仍尝试启动吗？')) return;
    if (launching || splash.active) return;
    const config = getConfig();
    setLaunching(true);
    const opening = splash.begin(mode);
    splash.progress({
      pct: 2, title: '正在准备启动', sub: '正在检查本地客户端与启动设置',
      logLine: `[Flowstrap] launch ${mode} · ${state.deployment.channel}`
    });
    await opening;
    if (cancelRequested) return finishLaunch({ mode, error: '启动流程已取消' });
    if (handlers.onLaunch) launchReady = true;
    const accountId = mode === 'studio' ? undefined : (accounts.getLaunchAccountId() || undefined);
    await runOperation('launch', { mode, config, ...(accountId ? { accountId } : {}), ...extra });
    if (handlers.onLaunch && launching) finishLaunch({ mode, started: true });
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
      keepInBackground: state.keepInBackground,
      appUpdateChannel: state.appUpdateChannel,
      theme: clone(state.theme),
      integrations: clone(state.integrations),
      overlay: clone(state.overlay),
      customApps: clone(state.customApps),
      engine: clone(state.engine),
      fastFlags: buildFlagsJson(),
      mods: clone(state.mods),
      modCatalog: clone(state.modCatalog),
      recentGames: clone(state.recentGames),
      font: state.font,
      customFont: clone(state.customFont),
      fontScope: state.fontScope,
      deployment: clone(state.deployment)
    };
  }

  function downloadJsonFile(filename, data) {
    const blob = new Blob([JSON.stringify(data, null, 2) + '\n'], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  }

  function openJsonModal() {
    document.getElementById('jsonModalTextarea').value = JSON.stringify(buildFlagsJson(), null, 2);
    document.getElementById('jsonHint').textContent = '复制可导出配置。应用导入会替换编辑器中的全部项目，保存配置后生效。';
    document.getElementById('jsonModal').showModal();
  }

  async function importFlagsObject(parsed) {
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new Error('请输入由 Flag 名称和值组成的 JSON 对象');
    }
    const entries = Object.entries(parsed);
    if (entries.length > 4096) throw new Error('最多导入 4096 项');
    const invalid = entries.find(([name, value]) =>
      !/^[A-Za-z][A-Za-z0-9_]{0,159}$/.test(name) ||
      !['boolean', 'number', 'string'].includes(typeof value) ||
      (typeof value === 'number' && (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value)))) ||
      (typeof value === 'string' && new TextEncoder().encode(value).length > 1024)
    );
    if (invalid) throw new Error(`「${invalid[0].slice(0, 80)}」名称或值无效，请检查格式和长度`);
    const validation = isTauri ? await tauri.call('validate_fast_flags', { mode: 'player', flags: parsed }) : null;
    const currentFlags = buildFlagsJson();
    const unchanged = Object.keys(parsed).length === Object.keys(currentFlags).length &&
      Object.entries(parsed).every(([name, value]) =>
        Object.prototype.hasOwnProperty.call(currentFlags, name) && currentFlags[name] === value
      );
    if (!unchanged) {
      state.fastFlags = flagsToRows(parsed);
      flagsEdited();
    }
    const rejected = validation?.rejected?.length;
    showSnackbar(`已导入 ${entries.length} 项${rejected ? `，其中 ${rejected} 项格式无效` : ''}`);
  }

  function bindWindowChrome() {
    if (!isTauri) return;
    const appWindow = getCurrentWindow();
    const maximize = document.getElementById('windowMaximizeBtn');
    const icon = maximize.querySelector('[data-ico]');
    const reportError = error => showSnackbar(`窗口操作失败：${error?.message || error}`, 'alert');

    async function syncMaximizeButton() {
      const maximized = await appWindow.isMaximized();
      document.documentElement.classList.toggle('maximized', maximized);
      const name = maximized ? 'windowRestore' : 'windowMaximize';
      if (icon.dataset.ico === name) return;
      icon.dataset.ico = name;
      icon.innerHTML = svgIcon(name);
      maximize.setAttribute('aria-label', maximized ? '还原' : '最大化');
    }

    document.getElementById('windowMinimizeBtn').addEventListener('click', () => appWindow.minimize().catch(reportError));
    maximize.addEventListener('click', () => appWindow.toggleMaximize().catch(reportError));
    document.getElementById('windowCloseBtn').addEventListener('click', () => appWindow.close().catch(reportError));
    document.getElementById('windowControls').hidden = false;

    // Also cover double-clicks on the drag region and OS window shortcuts.
    window.addEventListener('resize', () => syncMaximizeButton().catch(reportError));
    void syncMaximizeButton().catch(reportError);
  }

  let appUpdateBusy = false;
  let channelSaving = false;
  let updateTicket = 0;
  let retryTimer;
  let retryDelay = 60_000;
  const appCheck = document.getElementById('checkAppUpdateBtn');
  const appRestart = document.getElementById('installAppUpdateBtn');
  const appStatus = document.getElementById('appUpdateStatusLine');
  const appPill = document.getElementById('appVersionPill');
  const homeUpdateTitle = document.getElementById('homeUpdateTitle');
  let installedVersion = appVersion;
  let availableUpdate = null;
  let lastBannerSignature = '';

  function setAppUpdateVisualState(mode) {
    const card = document.getElementById('appUpdateSettings');
    const stage = document.getElementById('currentVersionBanner');
    const homeStage = document.getElementById('homeUpdateBanner');
    for (const el of [card, stage, homeStage]) {
      if (!el) continue;
      el.dataset.updateState = mode;
    }
  }

  function renderAppBanners() {
    const theme = { ...state.theme, color: activeThemeColor(), contrast: state.contrast };
    // Installed build identity is independent of the selected update feed.
    const channel = detectChannelFromVersion(installedVersion);
    const channelLabel = channel[0].toUpperCase() + channel.slice(1);
    document.getElementById('installedChannel').textContent = availableUpdate
      ? `启动器更新（${channelLabel}）`
      : `当前版本（${channelLabel}）`;
    appPill.textContent = availableUpdate
      ? `v${installedVersion} → v${availableUpdate.toVersion}`
      : `v${installedVersion}`;

    const stage = document.getElementById('currentVersionBanner');
    const home = document.getElementById('homeUpdateBanner');
    const spec = availableUpdate || { channel, version: installedVersion };
    const nextSig = availableUpdate
      ? `update:${availableUpdate.channel}:${availableUpdate.fromVersion}:${availableUpdate.toVersion}`
      : `current:${channel}:${installedVersion}`;
    const shouldMorph = Boolean(lastBannerSignature && lastBannerSignature !== nextSig);
    lastBannerSignature = nextSig;

    mountBanner(stage, spec, theme);
    if (shouldMorph) {
      stage.removeAttribute('data-morph');
      void stage.offsetWidth;
      stage.setAttribute('data-morph', 'true');
    }

    document.getElementById('homeAppUpdate').hidden = !availableUpdate;
    if (!availableUpdate) {
      home.replaceChildren();
      return;
    }
    home.replaceChildren(stage.firstElementChild.cloneNode(true));
    document.getElementById('homeUpdateVersion').textContent = `v${availableUpdate.toVersion}`;
  }

  function showUpdateArtwork(update) {
    availableUpdate = update;
    homeUpdateTitle.textContent = '发现启动器更新';
    renderAppBanners();
  }
  const selectSeedMode = bindChoice(document.getElementById('seedMode'), mode => {
    state.theme.colorMode = mode;
    applyTheme();
    markDirty(true);
  });

  const selectAppChannel = bindChoice(document.getElementById('appUpdateChannel'), changeAppChannel);

  function renderAppChannel() {
    selectAppChannel(state.appUpdateChannel);
    document.getElementById('appChannelHint').textContent = APP_CHANNELS[state.appUpdateChannel].hint;
  }

  function refreshAppChannel() {
    ++updateTicket;
    clearTimeout(retryTimer);
    retryDelay = 60_000;
    appRestart.hidden = true;
    showUpdateArtwork(null);
    appCheck.hidden = appCheck.disabled = appUpdateBusy = false;
    appStatus.removeAttribute('aria-busy');
    appStatus.textContent = '打开时自动检查并下载，退出时安装。';
    document.getElementById('appUpdateProgress').hidden = true;
    setAppUpdateVisualState('idle', 0);
    renderAppChannel();
    void checkAppUpdate(true);
  }

  async function changeAppChannel(channel) {
    if (channelSaving || appRestart.disabled || (isTauri && !state.desktopReady)) return renderAppChannel();
    channelSaving = true;
    try {
      if (isTauri) await tauri.call('set_app_update_channel', { channel });
      state.appUpdateChannel = channel;
      refreshAppChannel();
    } catch (error) {
      renderAppChannel();
      showSnackbar(`无法切换更新频道：${error?.message || error}`, 'alert');
    } finally {
      channelSaving = false;
    }
  }

  function retryAppUpdate() {
    retryTimer = setTimeout(() => void checkAppUpdate(true), retryDelay);
    retryDelay = Math.min(15 * 60_000, retryDelay * 2);
  }

  async function checkAppUpdate(silent = false) {
    if (appUpdateBusy || !appRestart.hidden) return;
    if (!isTauri || !state.desktopReady) {
      if (!silent) showSnackbar('请在 Flowstrap 桌面版中检查更新', 'alert');
      return;
    }
    clearTimeout(retryTimer);
    const requestId = ++updateTicket;
    appUpdateBusy = appCheck.disabled = true;
    setAppUpdateVisualState('checking', 0);
    appStatus.textContent = '正在检查启动器更新…';
    try {
      // Rust selects the release and keeps the verified installer until exit.
      const { release, staged, managed } = await tauri.call('check_app_update', { requestId });
      if (requestId !== updateTicket || release.channel !== state.appUpdateChannel) return;
      installedVersion = release.currentVersion;
      showUpdateArtwork(release.updateAvailable || staged ? {
        channel: release.channel, fromVersion: installedVersion, toVersion: release.latestVersion
      } : null);
      if (staged) {
        homeUpdateTitle.textContent = '启动器更新已就绪';
        appStatus.textContent = `v${release.latestVersion} 已就绪，退出 Flowstrap 时自动安装。`;
        appCheck.hidden = true;
        appRestart.hidden = false;
        setAppUpdateVisualState('ready', 100);
        if (!launching) showSnackbar(appStatus.textContent, 'checkCircle');
      } else if (!release.published) {
        setAppUpdateVisualState('idle', 0);
        appStatus.textContent = APP_CHANNELS[release.channel].empty;
        if (!silent) showSnackbar(appStatus.textContent);
        retryDelay = 60_000;
      } else if (!release.updateAvailable) {
        setAppUpdateVisualState('idle', 0);
        appStatus.textContent = release.currentVersion === release.latestVersion
          ? '已是最新版本。下次打开时自动检查。' : `频道最新版本为 v${release.latestVersion}，保留当前版本。`;
        if (!silent) showSnackbar(appStatus.textContent, 'checkCircle');
        retryDelay = 60_000;
      } else if (!managed) {
        setAppUpdateVisualState('idle', 0);
        appStatus.textContent = `发现 v${release.latestVersion}。当前副本未登记安装，不会自动替换。`;
      } else {
        setAppUpdateVisualState('idle', 0);
        appStatus.textContent = `v${release.latestVersion} 安装包尚未就绪，稍后自动重试。`;
        retryAppUpdate();
      }
    } catch (error) {
      if (requestId !== updateTicket) return;
      setAppUpdateVisualState('idle', 0);
      if (availableUpdate) homeUpdateTitle.textContent = '更新失败，稍后重试';
      appStatus.textContent = `启动器更新失败，稍后自动重试：${error?.message || error}`;
      if (!silent) showSnackbar(appStatus.textContent, 'alert');
      retryAppUpdate();
    } finally {
      if (requestId === updateTicket) {
        appStatus.removeAttribute('aria-busy');
        document.getElementById('appUpdateProgress').hidden = true;
        appUpdateBusy = appCheck.disabled = false;
      }
    }
  }

  async function installAppUpdate() {
    if (channelSaving || appUpdateBusy || appRestart.hidden || launching || splash.active) return;
    if (state.dirty) return showSnackbar('请先保存设置，再重启更新', 'alert');
    appUpdateBusy = appRestart.disabled = true;
    try {
      await tauri.call('restart_for_update');
    } catch (error) {
      appUpdateBusy = appRestart.disabled = false;
      showSnackbar(error?.message || String(error), 'alert');
    }
  }

  function bindEvents() {
    bindWindowChrome();
    overlay.bind();
    linkerReady = bindLinker(isTauri, {
      getLaunchAccounts: () => accounts.getAccounts(),
      onLinkChange: id => accounts.setLinkedAccountId(id)
    });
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
      applyTheme();
      markDirty(true);
    });

    // Keyboard shortcut: Ctrl+S / Cmd+S to save
    document.addEventListener('keydown', e => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        if (!splash.active) void runOperation('saveConfig', getConfig());
      }
    });

    // Hero Launch + Split Button Menu
    document.getElementById('heroLaunchBtn').addEventListener('click', () => triggerLaunch('player'));
    document.getElementById('menuLaunchStudio').addEventListener('click', () => triggerLaunch('studio'));
    document.getElementById('menuLaunchMulti').addEventListener('click', () => triggerLaunch('multi'));
    document.getElementById('menuCheckUpdate').addEventListener('click', () => void runOperation('checkUpdate', state.deployment.channel));
    document.getElementById('menuDemoLaunch').addEventListener('click', runDemoLaunchPreview);
    document.getElementById('previewSplashBtn').addEventListener('click', runDemoLaunchPreview);
    document.getElementById('checkUpdatePageBtn').addEventListener('click', () => void runOperation('checkUpdate', state.deployment.channel));
    document.getElementById('openAppUpdateBtn').addEventListener('click', () => switchPage('about'));
    document.getElementById('openCredits').addEventListener('click', () => switchPage('credits'));
    document.getElementById('backToAbout').addEventListener('click', () => switchPage('about'));
    document.getElementById('refreshCredits').addEventListener('click', loadCredits);
    document.querySelectorAll('[data-official-link]').forEach(el => {
      el.addEventListener('click', event => {
        if (isTauri || el.tagName !== 'A') event.preventDefault();
        void openOfficialLink(el.dataset.officialLink);
      });
    });
    appCheck.addEventListener('click', () => void checkAppUpdate(false));
    appRestart.addEventListener('click', () => void installAppUpdate());

    // Quick Place ID Join & Pin
    const placeInput = document.getElementById('quickPlaceInput');
    function handleQuickJoin() {
      const parsed = parsePlaceInput(placeInput.value);
      if (!parsed) { showSnackbar('请输入有效的 Place ID 或 Roblox 体验链接', 'alert'); return; }
      void triggerLaunch('player', { gameId: parsed.id });
    }
    document.getElementById('quickJoinBtn').addEventListener('click', handleQuickJoin);
    placeInput.addEventListener('keydown', e => { if (e.key === 'Enter') handleQuickJoin(); });
    document.getElementById('pinPlaceBtn').addEventListener('click', () => {
      const parsed = parsePlaceInput(placeInput.value);
      if (!parsed) { showSnackbar('请先输入有效的 Place ID 或体验链接再收藏', 'alert'); return; }
      if (state.pinnedPlaces.some(p => p.id === parsed.id)) {
        showSnackbar('该体验已在收藏列表中');
        return;
      }
      state.pinnedPlaces.unshift(parsed);
      state.pinnedPlaces = state.pinnedPlaces.slice(0, 12);
      savePinnedPlaces();
      renderPinnedPlaces();
      placeInput.value = '';
      showSnackbar(`已收藏 ${parsed.label}`);
    });

    document.getElementById('clearHistoryBtn').addEventListener('click', async () => {
      if (state.recentGames.length && await confirmAction('清空所有本地游玩记录？')) await runOperation('clearHistory');
    });

    // Integrations switches
    document.getElementById('hudTrackingGuide').addEventListener('click', () => {
      const control = document.getElementById('swActivityTracking');
      control.scrollIntoView({ block: 'center' });
      control.focus({ preventScroll: true });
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
          updateKPIs();
          markDirty(true);
          void configureActivityRuntime();
        });
      });

    document.getElementById('copyJoinLinkBtn').addEventListener('click', async () => {
      if (!joinStatus?.url || !state.integrations.discordJoin) return;
      try {
        await navigator.clipboard.writeText(joinStatus.url);
        showSnackbar('已复制当前服务器的加入链接');
      } catch {
        showSnackbar('无法写入剪贴板，请重试', 'alert');
      }
    });
    document.getElementById('discordAppId').addEventListener('input', e => {
      state.integrations.discordAppId = e.target.value.trim();
      validateDiscordAppIdUI();
      joinStatus = null;
      renderJoinStatus();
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
      renderCustomApps();
      markDirty(true);
      showSnackbar('已添加集成');
    });

    // Engine One-Click Presets
    document.querySelectorAll('#enginePresetGrid .preset-tile').forEach(tile => {
      tile.addEventListener('click', () => applyEnginePreset(tile.dataset.enginePreset));
    });

    // Official M3E Slider for FPS
    const fpsSlider = document.getElementById('fpsSlider');
    const fpsThumb = document.getElementById('fpsSliderThumb');
    function onFpsSliderEvent() {
      if (syncingFpsSlider) return;
      const val = Number(fpsThumb?.value ?? 0);
      if (Number.isNaN(val) || val === state.engine.fps) return;
      state.engine.fps = Math.max(0, Math.min(360, Math.round(val)));
      syncFpsSlider(state.engine.fps);
      updateKPIs();
      markDirty(true);
    }
    fpsSlider.addEventListener('input', onFpsSliderEvent);
    fpsSlider.addEventListener('change', onFpsSliderEvent);
    fpsThumb.addEventListener('input', onFpsSliderEvent);
    fpsThumb.addEventListener('change', onFpsSliderEvent);

    document.querySelectorAll('#fpsPresetChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.engine.fps = Number(btn.dataset.fps);
        syncControls();
        updateKPIs();
        markDirty(true);
      });
    });

    document.querySelectorAll('#resolutionModeGroup m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.engine.resolutionMode = btn.dataset.resMode || 'default';
        syncResolutionUI();
        markDirty(true);
      });
    });

    document.querySelectorAll('#resolutionPresetChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.engine.resolutionWidth = Number(btn.dataset.resW) || 1920;
        state.engine.resolutionHeight = Number(btn.dataset.resH) || 1080;
        if (state.engine.resolutionMode === 'default') state.engine.resolutionMode = 'window';
        syncResolutionUI();
        markDirty(true);
      });
    });

    const onCustomResolutionCommit = () => {
      const wInput = document.getElementById('resolutionWidthInput');
      const hInput = document.getElementById('resolutionHeightInput');
      const nextW = clampResolutionDim(wInput?.value, 640, 7680, state.engine.resolutionWidth || 1920);
      const nextH = clampResolutionDim(hInput?.value, 480, 4320, state.engine.resolutionHeight || 1080);
      state.engine.resolutionWidth = nextW;
      state.engine.resolutionHeight = nextH;
      if (wInput) wInput.value = String(nextW);
      if (hInput) hInput.value = String(nextH);
      syncResolutionUI();
      markDirty(true);
    };
    document.getElementById('resolutionWidthInput')?.addEventListener('change', onCustomResolutionCommit);
    document.getElementById('resolutionHeightInput')?.addEventListener('change', onCustomResolutionCommit);
    document.getElementById('useNativeResolutionBtn')?.addEventListener('click', () => {
      if (!cachedDisplayInfo) loadDisplayInfo();
      const nw = clampResolutionDim(cachedDisplayInfo?.width, 640, 7680, 1920);
      const nh = clampResolutionDim(cachedDisplayInfo?.height, 480, 4320, 1080);
      state.engine.resolutionWidth = nw;
      state.engine.resolutionHeight = nh;
      if (state.engine.resolutionMode === 'default') state.engine.resolutionMode = 'window';
      syncResolutionUI();
      markDirty(true);
    });

    ['selRenderer', 'selLighting', 'selTexture', 'selMsaa'].forEach(id => {
      document.getElementById(id).addEventListener('change', e => {
        const k = id === 'selRenderer' ? 'renderer' : id === 'selLighting' ? 'lighting' : id === 'selTexture' ? 'texture' : 'msaa';
        state.engine[k] = e.target.value;
        syncEngineToFlags(k);
        if (k === 'renderer') syncRendererWarning();
        renderFastFlags();
        updateKPIs();
        markDirty(true);
      });
    });
    document.getElementById('vulkanSwitchAutoBtn')?.addEventListener('click', () => {
      state.engine.renderer = 'Automatic';
      syncEngineToFlags('renderer');
      syncControls();
      renderFastFlags();
      updateKPIs();
      markDirty(true);
      showSnackbar('已切回「自动」渲染引擎');
    });
    document.getElementById('swDisableShadows').addEventListener('change', e => {
      state.engine.disableShadows = getSwitchState(e.target);
      syncEngineToFlags('disableShadows');
      renderFastFlags();
      updateKPIs();
      markDirty(true);
    });
    document.getElementById('swDisableAltEnter').addEventListener('change', e => {
      state.engine.disableAltEnter = getSwitchState(e.target);
      syncEngineToFlags('disableAltEnter');
      renderFastFlags();
      updateKPIs();
      markDirty(true);
    });
    document.getElementById('swDisableDpi').addEventListener('change', e => {
      if (getSwitchState(e.target)) upsertFastFlag(dpiScaleKey, 'True', 'ui');
      else removeFastFlags([dpiScaleKey]);
      flagsEdited();
    });
    document.getElementById('swReduceGrass').addEventListener('change', e => {
      if (getSwitchState(e.target)) {
        upsertFastFlag('FIntFRMMaxGrassDistance', '0', 'render');
        upsertFastFlag('FIntFRMMinGrassDistance', '0', 'render');
        upsertFastFlag('FIntGrassMovementReducedMotionFactor', '0', 'render');
      } else {
        removeFastFlags(grassKeys);
      }
      flagsEdited();
    });
    document.getElementById('swGraySky').addEventListener('change', e => {
      if (getSwitchState(e.target)) upsertFastFlag(graySkyKey, 'True', 'render');
      else removeFastFlags([graySkyKey]);
      flagsEdited();
    });

    // FastFlags Quick Allowlist Chips
    document.querySelectorAll('#quickFlagChips m3e-filter-chip').forEach(chip => {
      chip.addEventListener('change', () => {
        const name = chip.dataset.quickFlag;
        const val = chip.dataset.quickVal;
        if (chip.selected) upsertFastFlag(name, val, inferFlagCategory(name));
        else removeFastFlags([name]);
        flagsEdited();
      });
    });

    // FastFlags Search, Filter, Add, Clear, File Import/Export
    const ffSearchInput = document.getElementById('ffSearchInput');
    ffSearchInput.addEventListener('input', e => { state.ffSearch = e.target.value; renderFastFlags(); });
    document.getElementById('ffSearchBar').addEventListener('clear', () => { state.ffSearch = ''; renderFastFlags(); });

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

    document.getElementById('clearAllFlagsBtn').addEventListener('click', async () => {
      if (!state.fastFlags.length) return;
      if (!await confirmAction(`确定清空全部 ${state.fastFlags.length} 项 FastFlags？`)) return;
      state.fastFlags = [];
      flagsEdited();
      showSnackbar('已清空全部 FastFlags', 'trash');
    });

    const flagsFileInput = document.getElementById('flagsFileInput');
    document.getElementById('importFlagsFileBtn').addEventListener('click', () => flagsFileInput.click());
    flagsFileInput.addEventListener('change', async () => {
      const file = flagsFileInput.files?.[0];
      flagsFileInput.value = '';
      if (!file) return;
      try {
        const parsed = JSON.parse(await file.text());
        await importFlagsObject(parsed);
      } catch (error) {
        showSnackbar(error instanceof SyntaxError ? 'JSON 文件语法无效' : String(error.message || error), 'alert');
      }
    });
    document.getElementById('exportFlagsFileBtn').addEventListener('click', () => {
      downloadJsonFile('ClientAppSettings.json', buildFlagsJson());
      showSnackbar('已导出 ClientAppSettings.json');
    });

    // Mods
    document.getElementById('modsSearchInput').addEventListener('input', e => {
      state.modsSearch = e.target.value;
      renderMods();
    });
    document.getElementById('modsSearchBar').addEventListener('clear', () => {
      state.modsSearch = '';
      renderMods();
    });

    // Appearance
    document.getElementById('shuffleTimeColor').addEventListener('click', () => {
      if (state.theme.colorMode !== 'time') return;
      shuffleTimeColor();
      applyTheme();
    });
    document.getElementById('pinTimeColor').addEventListener('click', () => {
      state.theme.color = activeThemeColor();
      state.theme.colorMode = 'fixed';
      applyTheme();
      markDirty(true);
    });
    document.querySelectorAll('#seedSwatches .swatch-tile').forEach(btn => {
      btn.addEventListener('click', () => { state.theme.color = btn.dataset.color; applyTheme(); markDirty(true); });
    });
    const applyCustomSeed = e => {
      state.theme.colorMode = 'fixed';
      state.theme.color = e.target.value;
      applyTheme();
      markDirty(true);
    };
    const customPicker = document.getElementById('customSeedPicker');
    customPicker.addEventListener('input', applyCustomSeed);
    customPicker.addEventListener('change', applyCustomSeed);
    const selLanguageEl = document.getElementById('selLanguage');
    if (selLanguageEl) {
      selLanguageEl.value = getLocalePref();
      selLanguageEl.addEventListener('change', e => {
        const next = e.currentTarget?.value || selLanguageEl.value;
        if (next) void setLocale(next);
      });
    }
    onLocaleChange((_locale, pref) => {
      const el = document.getElementById('selLanguage');
      if (el && el.value !== pref) el.value = pref;
      updateKPIs();
    });
    document.querySelectorAll('#schemeChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => { if (!btn.checked) return; state.theme.scheme = btn.dataset.scheme; applyTheme(); markDirty(true); });
    });
    document.querySelectorAll('#contrastChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.contrast = btn.dataset.contrast;
        try { localStorage.setItem('flowstrap_contrast_v1', state.contrast); } catch (_) {}
        applyTheme();
      });
    });
    document.querySelectorAll('#variantChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => {
        if (!btn.checked) return;
        state.theme.variant = btn.dataset.variant;
        applyTheme();
        markDirty(true);
      });
    });
    document.getElementById('swExpressiveMotion').addEventListener('change', e => {
      state.theme.expressiveMotion = getSwitchState(e.target);
      applyTheme();
      markDirty(true);
    });
    document.querySelectorAll('#splashStyleChips m3e-button-segment').forEach(btn => {
      btn.addEventListener('change', () => { if (!btn.checked) return; state.theme.splashStyle = btn.dataset.style; applyTheme(); markDirty(true); });
    });

    // Deployment & Cache
    document.getElementById('selChannel').addEventListener('change', e => {
      state.deployment.channel = e.target.value;
      clearUpdateInfo();
      updateKPIs();
      markDirty(true);
      showSnackbar(`已切换渠道至 ${state.deployment.channel}`);
    });
    document.getElementById('swAutoUpdate').addEventListener('change', e => {
      state.deployment.autoUpdate = getSwitchState(e.target);
      markDirty(true);
    });
    document.getElementById('selDeployNetMode')?.addEventListener('change', e => {
      state.deployment.robloxNetworkMode = e.target.value || 'auto';
      syncDeploymentRelayUI();
      markDirty(true);
    });
    document.getElementById('selDeployRelayPreset')?.addEventListener('change', e => {
      const val = e.target.value;
      const customRow = document.getElementById('deployRelayCustomRow');
      const inpCustom = document.getElementById('inpDeployRelayCustom');
      if (val === DEPLOY_RELAY_CUSTOM) {
        if (customRow) customRow.hidden = false;
        const customVal = (inpCustom?.value || '').trim();
        if (customVal) state.deployment.relayProcessName = customVal;
      } else {
        if (customRow) customRow.hidden = true;
        state.deployment.relayProcessName = val || DEPLOY_RELAY_PRESETS[0];
      }
      markDirty(true);
    });
    document.getElementById('inpDeployRelayCustom')?.addEventListener('input', e => {
      const val = e.target.value.trim();
      if (val) state.deployment.relayProcessName = val;
      markDirty(true);
    });
    document.getElementById('testDeployRelayBtn')?.addEventListener('click', () => void testDeploymentRelay());
    document.getElementById('swKeepInBackground').addEventListener('change', async e => {
      const control = e.currentTarget;
      const previous = state.keepInBackground;
      const enabled = getSwitchState(control);
      state.keepInBackground = enabled;
      control.disabled = true;
      try {
        if (isTauri) await tauri.call('set_keep_in_background', { enabled });
        showSnackbar(enabled ? '关闭窗口后将保留在系统托盘' : '关闭窗口后将退出 Flowstrap');
      } catch (error) {
        state.keepInBackground = previous;
        setSwitchState(control, previous);
        showSnackbar(String(error), 'alert');
      } finally {
        control.disabled = false;
      }
    });
    document.getElementById('fetchVersionsBtn')?.addEventListener('click', () => void fetchRobloxVersions());
    document.getElementById('selVersionTarget')?.addEventListener('change', e => {
      versionTarget = e.target.value === 'studio' ? 'studio' : 'player';
      renderCustomVersionUI();
    });
    document.getElementById('selCustomVersion')?.addEventListener('change', e => {
      state.deployment[pinnedKeyFor()] = (e.target.value || '').trim().toLowerCase();
      markDirty(true);
      renderCustomVersionUI();
    });
    document.getElementById('inpCustomVersion')?.addEventListener('input', e => {
      state.deployment[pinnedKeyFor()] = e.target.value.trim().toLowerCase();
      markDirty(true);
      const dlBtn = document.getElementById('downloadVersionBtn');
      const clearBtn = document.getElementById('clearCustomVersionBtn');
      const hasVal = Boolean(state.deployment[pinnedKeyFor()]);
      if (dlBtn) dlBtn.disabled = !hasVal || downloadingCustomVersion;
      if (clearBtn) clearBtn.disabled = !hasVal || downloadingCustomVersion;
    });
    document.getElementById('clearCustomVersionBtn')?.addEventListener('click', () => {
      state.deployment[pinnedKeyFor()] = '';
      markDirty(true);
      renderCustomVersionUI();
      showSnackbar('已恢复为跟随分支最新版本');
    });
    document.getElementById('downloadVersionBtn')?.addEventListener('click', () => void downloadCustomRobloxVersion());
    document.getElementById('cleanCacheBtn').addEventListener('click', () => {
      void runOperation('cleanCache', state.cacheItems.filter(c => c.selected));
    });
    document.getElementById('rescanCacheBtn').addEventListener('click', () => {
      void runOperation('scanCache');
    });

    // Full Config Backup & Restore
    const fullConfigFileInput = document.getElementById('fullConfigFileInput');
    document.getElementById('exportFullConfigBtn').addEventListener('click', () => {
      const backup = getConfig();
      backup.customApps = []; // Never export machine-specific local exe paths
      downloadJsonFile('flowstrap-backup.json', backup);
      showSnackbar('已导出完整配置备份');
    });
    document.getElementById('importFullConfigBtn').addEventListener('click', () => fullConfigFileInput.click());
    fullConfigFileInput.addEventListener('change', async () => {
      const file = fullConfigFileInput.files?.[0];
      fullConfigFileInput.value = '';
      if (!file) return;
      try {
        const parsed = JSON.parse(await file.text());
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('备份文件格式无效');
        const next = hydrateState({
          theme: parsed.theme,
          engine: parsed.engine,
          fastFlags: parsed.fastFlags,
          font: parsed.font,
          fontScope: parsed.fontScope,
          customFont: parsed.customFont,
          deployment: parsed.deployment
        });
        state.theme = next.theme;
        state.engine = next.engine;
        state.fastFlags = next.fastFlags;
        state.font = next.font;
        state.fontScope = next.fontScope;
        state.customFont = next.customFont;
        state.deployment = next.deployment;
        clearUpdateInfo();
        loadDisplayInfo();
  initRender();
        markDirty(true);
        showSnackbar('已导入配置备份，点击「保存配置」生效');
      } catch (error) {
        showSnackbar(error instanceof SyntaxError ? '备份文件 JSON 语法无效' : String(error.message || error), 'alert');
      }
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
        ...clone(DEFAULT_STATE),
        activePage: previous.activePage,
        sidebarCollapsed: previous.sidebarCollapsed,
        desktopReady: previous.desktopReady,
        capabilities: previous.capabilities,
        playerAllowedFlags: previous.playerAllowedFlags,
        playerAllowlistUpdatedAt: previous.playerAllowlistUpdatedAt,
        cacheItems: previous.cacheItems,
        recentGames: previous.recentGames,
        pinnedPlaces: previous.pinnedPlaces,
        mods: previous.mods.map(m => ({ ...m, enabled: false }))
      };
      if (isTauri && !await runOperation('saveConfig', getConfig())) { state = previous; return; }
      document.getElementById('ffSearchInput').value = '';
      selectSegment('ffFilterChips', segment => segment.dataset.cat === 'all');
      loadDisplayInfo();
  initRender();
      if (previous.appUpdateChannel !== state.appUpdateChannel) refreshAppChannel();
      if (!isTauri) showSnackbar('已重置界面配置');
    });

    // JSON Modal
    document.getElementById('openJsonBtn').addEventListener('click', openJsonModal);
    document.getElementById('importFlagsBtn').addEventListener('click', openJsonModal);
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
    document.getElementById('formatJsonBtn').addEventListener('click', () => {
      try {
        editor.value = JSON.stringify(JSON.parse(editor.value), null, 2);
        hint.textContent = '已格式化 JSON';
      } catch (error) {
        hint.textContent = `JSON 语法无效：${error.message}`;
      }
    });
    document.getElementById('copyJsonBtn').addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(editor.value);
        hint.textContent = '已复制到剪贴板';
      } catch (_) {
        editor.focus();
        editor.select();
        hint.textContent = '无法自动复制，已选中内容，请按 Ctrl+C 复制。';
      }
    });
    document.getElementById('applyJsonImportBtn').addEventListener('click', async () => {
      try {
        const source = editor.value;
        const parsed = JSON.parse(source);
        await importFlagsObject(parsed);
        if (dialog.open) dialog.close();
      } catch (error) {
        hint.textContent = error instanceof SyntaxError ? `JSON 语法无效，请检查括号、引号和逗号。${error.message}` : String(error.message || error);
      }
    });
  }

  function initRender() {
    renderAppChannel();
    hydrateIcons();
    populateAllowlistDatalist();
    applyTheme();
    syncFlagsToEngine();
    renderPinnedPlaces();
    renderRecentGames();
    renderCustomApps();
    renderFastFlags();
    catalog.sync();
    renderMods();
    void gameFonts.render();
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
      renderFastFlags();
      updateKPIs();
    },
    setLaunchProgress,
    toast: showSnackbar
  };

  let linkerReady = null;
  const accounts = createAccountsManager({
    call: tauri.call.bind(tauri),
    isTauri,
    showSnackbar,
    confirmAction,
    escapeHTML,
    svgIcon,
    onChange: () => {
      if (linkerReady) void linkerReady.then(api => api?.refreshAccounts?.());
    },
    onNavigate: page => switchPage(page),
    onLaunch: () => { void triggerLaunch('player'); }
  });
  const catalog = createModCatalog({
    getState: () => state, call: tauri.call.bind(tauri), isTauri, mergeMods,
    renderMods, markDirty, showSnackbar, escapeHTML, svgIcon, selectSegment
  });
  bindEvents();
  document.querySelectorAll('m3e-switch[id], m3e-select[id]').forEach(control => {
    const title = control.closest('.m3e-list-item')?.querySelector('.item-title');
    if (title) control.setAttribute('aria-label', title.textContent);
  });
  loadDisplayInfo();
  initRender();
  function syncDocumentVisibility() {
    document.documentElement.classList.toggle('is-bg-paused', document.hidden);
    if (!document.hidden) checkTimePalette();
  }
  syncDocumentVisibility();
  setInterval(() => {
    if (!document.hidden) checkTimePalette();
  }, 60_000);
  document.addEventListener('visibilitychange', syncDocumentVisibility);
  if (isTauri) {
    setAppLoading(true);
    void tauri.bindEvents().then(() => tauri.hydrate()).then(() => { void checkAppUpdate(true); }).catch(showStartupError);
  } else {
    document.getElementById('engineAllowlistStatus').textContent = '网页预览模式。所有界面与配置逻辑均可交互体验，完整安装与启动请在 Windows 桌面版使用。';
  }
})();
