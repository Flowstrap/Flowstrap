import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import '@m3e/web/checkbox';
import { bindChoice } from './overlay-controls.js';
import { getTimeColor } from './time-palette.js';

export const overlayDefaults = {
  enabled: true, shortcut: 'Alt+F', saveShortcut: 'Alt+Shift+S', autoReplay: true, monitorFallback: false,
  showcase: false, thirdPartyOverlay: false,
  chatEnabled: true, chatShortcut: 'Alt+J', chatX: 100, chatY: 100, chatOpacity: 85, chatLines: 5, chatAvatars: true,
  hud: true, hudRegion: true, hudPerformance: true, hudClock: true, hudCapture: true,
  hudLyrics: true, hudLyricsTranslation: true, hudLyricsAutoWidth: true, hudLyricsOffsetMs: 0,
  hudOpacity: 90, hudCompact: false,
};
const $ = id => document.getElementById(id);
const switches = {
  swOverlay: 'enabled', swAutoReplay: 'autoReplay', swOverlayHud: 'hud', swMonitorFallback: 'monitorFallback',
  swShowcase: 'showcase', swThirdPartyOverlay: 'thirdPartyOverlay',
  chatEnabled: 'chatEnabled', chatAvatars: 'chatAvatars',
  hudRegion: 'hudRegion', hudPerformance: 'hudPerformance', hudClock: 'hudClock', hudCapture: 'hudCapture',
  hudLyrics: 'hudLyrics', hudLyricsTranslation: 'hudLyricsTranslation', hudLyricsAutoWidth: 'hudLyricsAutoWidth',
};
const keys = { overlayShortcut: 'shortcut', replayShortcut: 'saveShortcut', chatShortcut: 'chatShortcut' };
const anchors = ['左上角', '顶部居中', '右上角', '左侧居中', '正中间', '右侧居中', '左下角', '底部居中', '右下角'];
const percent = n => Math.round(Math.max(0, Math.min(100, n)));

function drawAnchor({ chatX: x, chatY: y }) {
  const marker = $('chatMarker');
  marker.style.left = `${2.5 + x * .67}%`;
  marker.style.top = `${3 + y * .67}%`;
  let label = `${x}% · ${y}%`;
  $('chatPosition').querySelectorAll('button').forEach((button, i) => {
    const selected = x === i % 3 * 50 && y === Math.floor(i / 3) * 50;
    button.setAttribute('aria-pressed', String(selected));
    if (selected) label = anchors[i];
  });
  $('chatAnchor').textContent = label;
}

function bindPosition(prefs, move) {
  const grid = $('chatPosition');
  let drag, suppressClick = false;
  for (const [i, label] of anchors.entries()) {
    const button = document.createElement('button');
    button.type = 'button';
    button.title = label;
    button.setAttribute('aria-label', label);
    button.addEventListener('click', event => {
      if (!event.detail || !suppressClick) move(i % 3 * 50, Math.floor(i / 3) * 50);
    });
    grid.append(button);
  }
  grid.addEventListener('keydown', event => {
    const delta = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
    if (!delta || event.target.disabled) return;
    event.preventDefault();
    const step = event.shiftKey ? 5 : 1;
    move(prefs().chatX + delta[0] * step, prefs().chatY + delta[1] * step);
  });
  grid.addEventListener('pointerdown', e => {
    if (e.button || !e.isPrimary || !prefs().enabled || !prefs().chatEnabled) return;
    suppressClick = false;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, left: prefs().chatX, top: prefs().chatY };
  });
  grid.addEventListener('pointermove', e => {
    if (drag?.id !== e.pointerId || !e.buttons) return;
    const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!suppressClick && Math.hypot(dx, dy) < 3) return;
    if (!suppressClick) grid.setPointerCapture(e.pointerId);
    suppressClick = true;
    move(drag.left + 100 * dx / (grid.clientWidth * .67), drag.top + 100 * dy / (grid.clientHeight * .67));
  });
  for (const event of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    grid.addEventListener(event, () => { drag = null; });
  }
}
const display = chord => chord.replaceAll('+', ' + ');

function keyName(e) {
  if (e.metaKey || !(e.ctrlKey || e.shiftKey || e.altKey)) return;
  const key = /^(?:Key[A-Z]|Digit[0-9]|F(?:[1-9]|10|11))$/.test(e.code) && e.code.replace(/^(Key|Digit)/, '');
  if (!key) return;
  const name = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', key].filter(Boolean).join('+');
  return name === 'Alt+F4' ? null : name;
}

export function createOverlaySettings({ desktop, state, dirty, error, rejoin, rpc }) {
  let editing, lastSent, selectSize, selectLines, scheduled, recordingActive = false, capturingDisplay = false;
  function syncCaptureSwitches(prefs) {
    $('swShowcase').disabled = !prefs.enabled || recordingActive;
    $('swThirdPartyOverlay').disabled = !prefs.enabled || (recordingActive && capturingDisplay);
  }
  function change(field, value) {
    state().overlay[field] = value;
    dirty();
    void sync();
  }
  async function sync() {
    const model = state();
    const prefs = model.overlay;
    for (const [id, field] of Object.entries(switches)) $(id).checked = prefs[field];
    $('swOverlayHud').disabled = $('chatEnabled').disabled = !prefs.enabled;
    syncCaptureSwitches(prefs);
    const windowOnly = prefs.showcase || prefs.thirdPartyOverlay;
    $('swMonitorFallback').disabled = !prefs.enabled || windowOnly;
    $('swMonitorFallback').checked = !windowOnly && prefs.monitorFallback;
    $('fallbackHelp').textContent = windowOnly ? '展示模式下仅采集游戏窗口，保留原设置。' :
      '录制和自动回放都适用。可能录到通知或其他窗口，切出游戏时停止显示器采集。';
    $('rbChatState').hidden = !prefs.enabled || !prefs.chatEnabled;
    for (const control of $('chatSettings').querySelectorAll('button, m3e-button, m3e-slider, #chatAvatars')) {
      control.disabled = !prefs.enabled || !prefs.chatEnabled;
    }
    $('chatOpacityThumb').value = prefs.chatOpacity;
    $('chatOpacityValue').textContent = `${prefs.chatOpacity}%`;
    $('chatOpacityThumb').setAttribute('aria-valuetext', `${prefs.chatOpacity}%`);
    $('chatMarker').style.setProperty('--panel-opacity', String(prefs.chatOpacity / 100));
    selectLines?.(String(prefs.chatLines));
    drawAnchor(prefs);
    for (const control of $('hudSettings').querySelectorAll('m3e-checkbox, m3e-slider, m3e-button')) {
      control.disabled = !prefs.enabled || !prefs.hud;
    }
    const lyricsOff = !prefs.enabled || !prefs.hud || !prefs.hudLyrics;
    $('hudLyricsTranslation').disabled = lyricsOff;
    $('hudLyricsAutoWidth').disabled = lyricsOff;
    for (const btn of $('hudLyricsOffsetGroup').querySelectorAll('m3e-button')) {
      btn.disabled = lyricsOff;
    }
    const offsetMs = Number(prefs.hudLyricsOffsetMs) || 0;
    const offsetSec = (offsetMs / 1000).toFixed(1);
    $('hudLyricsOffsetReset').textContent = offsetMs > 0 ? `+${offsetSec}s` : `${offsetSec}s`;
    $('hudOpacityThumb').value = prefs.hudOpacity;
    $('hudOpacityValue').textContent = `${prefs.hudOpacity}%`;
    selectSize?.(prefs.hudCompact ? 'compact' : 'standard');
    for (const [id, field] of Object.entries(keys)) {
      $(id).textContent = editing === id ? '请按组合键…' : display(prefs[field]);
      $(id).setAttribute('aria-pressed', String(editing === id));
    }
    if (!desktop || !model.desktopReady) return;
    // Lit publishes the HCT roles on update. The native HUD uses those same
    // resolved colors, including high contrast and custom seeds.
    const theme = $('appTheme');
    await theme.updateComplete;
    const roles = [
      'surface', 'surface-container-high', 'surface-container-highest',
      'on-surface', 'on-surface-variant',
      'primary', 'primary-container', 'on-primary-container',
      'error', 'on-error',
    ];
    const hud = Object.fromEntries(roles.map(role => [role, window.FlowstrapMonet.readComputedHex(theme, '--sys-' + role)]));
    const seed = model.theme.colorMode === 'time' ? getTimeColor().hex : model.theme.color;
    const args = { prefs, theme: { ...model.theme, color: seed || model.theme.color, contrast: model.contrast, hud } };
    const next = JSON.stringify(args);
    if (next === lastSent) return;
    lastSent = next;
    void invoke('configure_overlay', args).catch(e => { lastSent = null; error(String(e)); });
  }
  function bind() {
    selectSize = bindChoice($('hudSize'), value => change('hudCompact', value === 'compact'));
    selectLines = bindChoice($('chatLines'), value => change('chatLines', Number(value)));
    const stepLyricsOffset = delta => {
      const next = Math.max(-5000, Math.min(5000, (Number(state().overlay.hudLyricsOffsetMs) || 0) + delta));
      change('hudLyricsOffsetMs', next);
    };
    $('hudLyricsOffsetMinus').addEventListener('click', () => stepLyricsOffset(-200));
    $('hudLyricsOffsetPlus').addEventListener('click', () => stepLyricsOffset(200));
    $('hudLyricsOffsetReset').addEventListener('click', () => change('hudLyricsOffsetMs', 0));
    const schedule = () => {
      dirty();
      cancelAnimationFrame(scheduled);
      scheduled = requestAnimationFrame(() => sync());
    };
    bindPosition(() => state().overlay, (x, y) => {
      const prefs = state().overlay;
      prefs.chatX = percent(x);
      prefs.chatY = percent(y);
      drawAnchor(prefs);
      schedule();
    });
    for (const field of ['hudOpacity', 'chatOpacity']) {
      $(field).addEventListener('input', () => {
        const value = Math.round(Number($(field + 'Thumb').value));
        $(field + 'Value').textContent = `${value}%`;
        state().overlay[field] = value;
        schedule();
      });
    }
    for (const [id, field] of Object.entries(switches)) {
      $(id).addEventListener('change', () => change(field, $(id).checked));
    }
    for (const [id, field] of Object.entries(keys)) {
      const end = () => { editing = null; sync(); };
      $(id).addEventListener('click', () => {
        editing = editing === id ? null : id;
        $(id).focus();
        sync();
      });
      $(id).addEventListener('focusout', () => { if (editing === id) end(); });
      $(id).addEventListener('keydown', e => {
        if (editing !== id || e.key === 'Tab') return;
        e.stopPropagation();
        e.preventDefault();
        if (e.repeat || ['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
        if (e.key === 'Escape') return end();
        const chord = keyName(e);
        if (!chord) return error('请搭配 Ctrl、Alt 或 Shift，使用字母、数字或 F1–F11');
        if (Object.values(keys).some(key => key !== field && state().overlay[key] === chord)) {
          return error('菜单、保存回放和回复弹幕的快捷键不能重复');
        }
        $('hotkeyStatus').textContent = '';
        state().overlay[field] = chord;
        dirty();
        end();
      }, true);
    }
    $('flagsRejoin').addEventListener('click', async () => {
      if (!desktop) return error('请在 Windows 桌面版中使用');
      try {
        const { room } = await invoke('overlay_snapshot');
        if (!room?.link) return error('请开启活动追踪，并在单个 Player 中加入公开服务器');
        await rejoin(room.jobId);
      } catch (e) { error(String(e)); }
    });
  }
  async function events() {
    await listen('flowstrap:hotkey-status', e => { $('hotkeyStatus').textContent = e.payload; });
    await listen('flowstrap:rejoin', ({payload}) => rejoin(payload.job, payload.rematch));
    await listen('flowstrap:overlay-replay', e => change('autoReplay', e.payload));
    await listen('flowstrap:overlay-chat', e => change('chatEnabled', e.payload));
    await listen('flowstrap:overlay-rpc', e => rpc(e.payload));
    $('stopCapture').addEventListener('click', () => {
      void invoke('overlay_action', { action: 'stop' }).catch(e => error(String(e)));
    });
    await listen('flowstrap:capture', e => {
      const { recording, replay, monitor, message, encoder, pending, saving, nvidia, showcase } = e.payload;
      recordingActive = !!recording;
      capturingDisplay = !!monitor;
      syncCaptureSwitches(state().overlay);
      $('stopCapture').hidden = nvidia || !(recording || replay);
      const text = nvidia ? 'NVIDIA App 正在录制，Flowstrap 录制与回放已停用' : pending ? '正在准备采集…' : recording || replay ?
        [monitor ? '显示器' : showcase ? '游戏窗口与叠加层' : '游戏窗口', encoder, recording && '录制中', saving ? '正在保存回放…' : replay && '自动缓冲中'].filter(Boolean).join(' · ') :
        message || '';
      if ($('captureInfo').textContent !== text) $('captureInfo').textContent = text;
    });
  }
  return { bind, events, sync };
}
