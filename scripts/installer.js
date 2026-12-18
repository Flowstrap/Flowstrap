(function () {
  const DEFAULT_PATH = '%LocalAppData%\\Flowstrap';

  const MODE_META = {
    install: {
      heroTitle: 'Flowstrap',
      heroSub: 'Roblox 启动器安装程序',
      primaryBtn: '安装',
      startBtn: '开始安装',
      progressTitle: '正在安装',
      completeTitle: '安装完成',
      steps: ['检查目录', '下载文件', '写入快捷方式与协议']
    },
    uninstall: {
      heroTitle: '卸载 Flowstrap',
      heroSub: '移除程序与快捷方式',
      primaryBtn: '卸载',
      startBtn: '确认卸载',
      progressTitle: '正在卸载',
      completeTitle: '已卸载',
      steps: ['检查进程', '移除协议与快捷方式', '删除程序文件']
    }
  };

  const state = {
    mode: 'install', // 'install' | 'uninstall'
    step: 0,         // 0: start, 1: options, 2: progress, 3: complete
    busy: false,
    progress: 0,
    activeTaskIndex: -1,
    theme: { seed: '#00AEC9', scheme: 'dark', variant: 'expressive' },
    options: {
      installPath: DEFAULT_PATH,
      desktopShortcut: true,
      startMenuShortcut: true,
      registerProtocol: true
    },
    uninstallOptions: {
      keepConfig: true,
      restoreProtocol: true
    }
  };

  const listeners = {};
  let simTimer = null;

  function emit(event, payload) {
    let prevented = false;
    const evt = { type: event, detail: payload, preventDefault() { prevented = true; } };
    (listeners[event] || []).forEach(fn => { try { fn(evt); } catch (e) { console.error(e); } });
    return !prevented;
  }

  function toast(msg) {
    const el = document.getElementById('snackbar');
    if (!el) return;
    el.textContent = msg;
    el.classList.add('show');
    clearTimeout(el._t);
    el._t = setTimeout(() => el.classList.remove('show'), 2200);
  }

  function applyTheme() {
    const themeEl = document.getElementById('m3eTheme');
    if (themeEl) {
      themeEl.setAttribute('color', state.theme.seed);
      themeEl.setAttribute('scheme', state.theme.scheme);
      themeEl.setAttribute('variant', state.theme.variant);
    }
    if (window.FlowstrapMonet) {
      window.FlowstrapMonet.apply(state.theme.seed, state.theme.scheme, state.theme.variant);
    }
    const btn = document.getElementById('schemeToggleBtn');
    if (btn) {
      btn.innerHTML = `<span class="ico">${window.FlowstrapIcons.svg(state.theme.scheme === 'dark' ? 'sun' : 'moon')}</span>`;
      btn.title = state.theme.scheme === 'dark' ? '浅色' : '深色';
    }
  }

  function setMode(mode) {
    if (state.busy || !MODE_META[mode]) return;
    state.mode = mode;
    if (state.step === 3) state.step = 0;
    renderAll();
    emit('modeChange', { mode });
  }

  function goToStep(idx) {
    if (state.busy && idx !== 2) return;
    state.step = Math.max(0, Math.min(3, idx));
    closeMenus();
    renderAll();
    emit('stepChange', { step: state.step, mode: state.mode });
  }

  function closeMenus() {
    document.querySelectorAll('.split-menu.open').forEach(m => m.classList.remove('open'));
    document.querySelectorAll('.split-trailing.open').forEach(b => b.classList.remove('open'));
  }

  function syncSwitch(id, val) {
    const el = document.getElementById(id);
    if (!el) return;
    if (val) el.setAttribute('selected', '');
    else el.removeAttribute('selected');
    if ('selected' in el) el.selected = Boolean(val);
  }

  function renderAll() {
    const meta = MODE_META[state.mode];
    const isUninstall = state.mode === 'uninstall';

    document.querySelectorAll('.step-view').forEach((v, i) => v.classList.toggle('active', i === state.step));

    // Rail
    const railLabels = ['开始', '选项', isUninstall ? '卸载' : '安装', '完成'];
    document.querySelectorAll('.step-item').forEach((btn, idx) => {
      btn.classList.toggle('active', idx === state.step);
      btn.classList.toggle('done', idx < state.step);
      btn.disabled = state.busy || (idx === 2 && state.step < 2) || (idx === 3 && state.step < 3);
      btn.querySelector('.step-label').textContent = railLabels[idx];
      btn.querySelector('.step-badge').innerHTML = idx < state.step
        ? `<span class="ico sm">${window.FlowstrapIcons.svg('check')}</span>`
        : String(idx + 1);
    });

    // Topbar
    const topTitles = ['开始', isUninstall ? '卸载选项' : '安装选项', meta.progressTitle, '完成'];
    document.getElementById('topbarTitle').textContent = topTitles[state.step];

    // Welcome
    document.getElementById('welcomeHero').classList.toggle('mode-uninstall', isUninstall);
    document.getElementById('heroTitle').textContent = meta.heroTitle;
    document.getElementById('heroSub').textContent = meta.heroSub;
    document.getElementById('welcomeSplitWrap').classList.toggle('danger', isUninstall);
    document.getElementById('welcomePrimaryBtn').innerHTML =
      `<span class="ico">${window.FlowstrapIcons.svg(isUninstall ? 'trash' : 'download')}</span><span>${meta.primaryBtn}</span>`;
    document.getElementById('menuSwitchMode').innerHTML = isUninstall
      ? `<span class="ico sm">${window.FlowstrapIcons.svg('download')}</span><span>切换到安装</span>`
      : `<span class="ico sm">${window.FlowstrapIcons.svg('trash')}</span><span>卸载 Flowstrap</span>`;

    // Options
    document.getElementById('optionsInstallGroup').style.display = isUninstall ? 'none' : 'flex';
    document.getElementById('optionsUninstallGroup').style.display = isUninstall ? 'flex' : 'none';
    const pathInput = document.getElementById('installPathInput');
    if (pathInput.value !== state.options.installPath) pathInput.value = state.options.installPath;
    syncSwitch('swDesktop', state.options.desktopShortcut);
    syncSwitch('swStartMenu', state.options.startMenuShortcut);
    syncSwitch('swProtocol', state.options.registerProtocol);
    syncSwitch('swUnKeepCfg', state.uninstallOptions.keepConfig);
    syncSwitch('swUnRestoreProto', state.uninstallOptions.restoreProtocol);

    // Progress
    renderProgress();

    // Complete
    document.getElementById('completeHero').classList.toggle('mode-uninstall', isUninstall);
    document.getElementById('completeTitle').textContent = meta.completeTitle;
    document.getElementById('completePath').textContent = isUninstall ? '' : state.options.installPath;
    document.getElementById('completeLaunchBtn').style.display = isUninstall ? 'none' : 'inline-flex';

    // Bottom Bar
    const bar = document.getElementById('bottomBar');
    if (state.step === 0) {
      bar.innerHTML = `
        <button type="button" class="m3-btn tonal" id="btnCustomize">
          <span class="ico sm">${window.FlowstrapIcons.svg('tune')}</span>
          <span>自定义</span>
        </button>`;
      document.getElementById('btnCustomize').addEventListener('click', () => goToStep(1));
    } else if (state.step === 1) {
      bar.innerHTML = `
        <button type="button" class="m3-btn surface" id="btnBack">
          <span class="ico sm">${window.FlowstrapIcons.svg('arrowLeft')}</span>
          <span>返回</span>
        </button>
        <button type="button" class="m3-btn filled ${isUninstall ? 'danger' : ''}" id="btnRun">
          <span>${meta.startBtn}</span>
          <span class="ico sm">${window.FlowstrapIcons.svg('arrowRight')}</span>
        </button>`;
      document.getElementById('btnBack').addEventListener('click', () => goToStep(0));
      document.getElementById('btnRun').addEventListener('click', () => startExecution());
    } else if (state.step === 2) {
      bar.innerHTML = `
        <button type="button" class="m3-btn surface" id="btnCancel">
          <span class="ico sm">${window.FlowstrapIcons.svg('close')}</span>
          <span>取消</span>
        </button>`;
      document.getElementById('btnCancel').addEventListener('click', () => cancelExecution());
    } else {
      bar.innerHTML = `
        <button type="button" class="m3-btn tonal" id="btnClose">关闭</button>`;
      document.getElementById('btnClose').addEventListener('click', () => {
        emit('close', { mode: state.mode });
        toast('已触发关闭');
      });
    }
  }

  function renderProgress() {
    const meta = MODE_META[state.mode];
    const isUninstall = state.mode === 'uninstall';
    const pct = Math.max(0, Math.min(100, Math.round(state.progress)));

    document.getElementById('morphLoader').classList.toggle('danger', isUninstall);
    document.getElementById('progressPct').classList.toggle('danger', isUninstall);
    document.getElementById('wavyActiveWrap').classList.toggle('danger', isUninstall);
    document.getElementById('wavyStopDot').style.background = isUninstall ? 'var(--sys-error)' : 'var(--sys-primary)';

    document.getElementById('progressPct').textContent = `${pct}%`;
    document.getElementById('wavyActiveWrap').style.width = `${pct}%`;
    document.getElementById('progressStageTitle').textContent =
      state.activeTaskIndex >= 0 ? (meta.steps[state.activeTaskIndex] || meta.progressTitle) : meta.progressTitle;

    document.getElementById('taskStepsList').innerHTML = meta.steps.map((label, idx) => {
      let cls = '', text = '等待';
      if (idx < state.activeTaskIndex || pct === 100) { cls = 'done'; text = '完成'; }
      else if (idx === state.activeTaskIndex) { cls = 'running'; text = '进行中'; }
      return `
        <div class="m3e-list-item">
          <div class="item-title">${label}</div>
          <span class="task-status-chip ${cls}">
            ${cls === 'done' ? `<span class="ico sm">${window.FlowstrapIcons.svg('check')}</span>` : ''}
            <span>${text}</span>
          </span>
        </div>`;
    }).join('');
  }

  function getPayload() {
    return {
      mode: state.mode,
      theme: { ...state.theme },
      options: { ...state.options },
      uninstallOptions: { ...state.uninstallOptions }
    };
  }

  function startExecution() {
    if (state.busy) return;
    state.busy = true;
    state.progress = 0;
    state.activeTaskIndex = 0;
    state.step = 2;
    closeMenus();
    renderAll();

    if (emit('start', getPayload())) {
      clearInterval(simTimer);
      let tick = 0;
      const total = 36;
      const stepsLen = MODE_META[state.mode].steps.length;
      simTimer = setInterval(() => {
        tick += 1;
        state.progress = Math.min(100, Math.round((tick / total) * 100));
        state.activeTaskIndex = Math.min(stepsLen - 1, Math.floor((state.progress / 100) * stepsLen));
        renderProgress();
        if (tick >= total) {
          clearInterval(simTimer);
          simTimer = null;
          completeExecution();
        }
      }, 90);
    }
  }

  function completeExecution() {
    clearInterval(simTimer);
    simTimer = null;
    state.busy = false;
    state.progress = 100;
    state.activeTaskIndex = MODE_META[state.mode].steps.length;
    state.step = 3;
    renderAll();
    emit('complete', getPayload());
  }

  function cancelExecution() {
    clearInterval(simTimer);
    simTimer = null;
    state.busy = false;
    state.progress = 0;
    state.activeTaskIndex = -1;
    state.step = 1;
    renderAll();
    emit('cancel', { mode: state.mode });
  }

  function bindSwitch(id, getter, setter) {
    const el = document.getElementById(id);
    if (!el) return;
    el.addEventListener('change', () => {
      setter(Boolean(el.selected));
      emit('optionsChange', getPayload());
    });
    el.addEventListener('click', () => {
      if (!customElements.get('m3e-switch')) {
        const nextVal = !getter();
        setter(nextVal);
        syncSwitch(id, nextVal);
        emit('optionsChange', getPayload());
      }
    });
  }

  function initEvents() {
    document.querySelectorAll('.step-item').forEach((btn, idx) => {
      btn.addEventListener('click', () => goToStep(idx));
    });

    document.getElementById('schemeToggleBtn').addEventListener('click', () => {
      state.theme.scheme = state.theme.scheme === 'dark' ? 'light' : 'dark';
      applyTheme();
    });

    document.getElementById('welcomePrimaryBtn').addEventListener('click', () => {
      if (state.mode === 'install') startExecution();
      else goToStep(1);
    });

    const toggle = document.getElementById('welcomeSplitToggle');
    const menu = document.getElementById('welcomeSplitMenu');
    toggle.addEventListener('click', e => {
      e.stopPropagation();
      const open = !menu.classList.contains('open');
      closeMenus();
      menu.classList.toggle('open', open);
      toggle.classList.toggle('open', open);
    });
    document.getElementById('menuCustom').addEventListener('click', () => {
      closeMenus();
      goToStep(1);
    });
    document.getElementById('menuSwitchMode').addEventListener('click', () => {
      closeMenus();
      setMode(state.mode === 'install' ? 'uninstall' : 'install');
    });
    document.addEventListener('click', closeMenus);

    const pathInput = document.getElementById('installPathInput');
    pathInput.addEventListener('input', () => {
      state.options.installPath = pathInput.value;
      emit('optionsChange', getPayload());
    });
    document.getElementById('browsePathBtn').addEventListener('click', () => {
      if (emit('browseDirectory', { currentPath: state.options.installPath })) {
        toast('已触发目录选择');
      }
    });

    document.getElementById('completeLaunchBtn').addEventListener('click', () => {
      emit('launch', getPayload());
      toast('正在启动 Flowstrap');
    });

    bindSwitch('swDesktop', () => state.options.desktopShortcut, v => state.options.desktopShortcut = v);
    bindSwitch('swStartMenu', () => state.options.startMenuShortcut, v => state.options.startMenuShortcut = v);
    bindSwitch('swProtocol', () => state.options.registerProtocol, v => state.options.registerProtocol = v);
    bindSwitch('swUnKeepCfg', () => state.uninstallOptions.keepConfig, v => state.uninstallOptions.keepConfig = v);
    bindSwitch('swUnRestoreProto', () => state.uninstallOptions.restoreProtocol, v => state.uninstallOptions.restoreProtocol = v);
  }

  window.FlowstrapInstallerAPI = {
    getState: () => getPayload(),
    setMode,
    goToStep,
    setInstallPath(path) {
      if (!path) return;
      state.options.installPath = String(path);
      renderAll();
    },
    setTheme({ seed, scheme, variant } = {}) {
      if (seed) state.theme.seed = seed;
      if (scheme) state.theme.scheme = scheme;
      if (variant) state.theme.variant = variant;
      applyTheme();
    },
    setProgress({ percent, stepIndex } = {}) {
      if (typeof percent === 'number') state.progress = percent;
      if (typeof stepIndex === 'number') state.activeTaskIndex = stepIndex;
      if (state.step !== 2) { state.step = 2; state.busy = true; }
      renderProgress();
    },
    complete() { completeExecution(); },
    fail(msg) {
      clearInterval(simTimer);
      simTimer = null;
      state.busy = false;
      toast(msg || '操作失败');
    },
    on(event, fn) {
      if (!listeners[event]) listeners[event] = [];
      listeners[event].push(fn);
      return () => { listeners[event] = listeners[event].filter(h => h !== fn); };
    },
    toast
  };

  window.addEventListener('DOMContentLoaded', () => {
    window.FlowstrapIcons.hydrate();
    initEvents();
    applyTheme();
    renderAll();
  });
})();
