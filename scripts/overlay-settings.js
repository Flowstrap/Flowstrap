import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export const overlayDefaults = { enabled: true, shortcut: 'Alt+F', saveShortcut: 'Alt+Shift+S', autoReplay: true, hud: false, monitorFallback: false };
const $ = id => document.getElementById(id);
const switches = { swOverlay: 'enabled', swAutoReplay: 'autoReplay', swOverlayHud: 'hud', swMonitorFallback: 'monitorFallback' };
const keys = { overlayShortcut: 'shortcut', replayShortcut: 'saveShortcut' };
const display = chord => chord.replaceAll('+', ' + ');

function keyName(e) {
  if (e.metaKey || !(e.ctrlKey || e.shiftKey || e.altKey)) return;
  const key = /^(?:Key[A-Z]|Digit[0-9]|F(?:[1-9]|10|11))$/.test(e.code) && e.code.replace(/^(Key|Digit)/, '');
  if (!key) return;
  const name = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', key].filter(Boolean).join('+');
  return name === 'Alt+F4' ? null : name;
}

export function createOverlaySettings({ desktop, state, dirty, error, rejoin, rpc }) {
  let editing, lastSent;
  async function sync() {
    const model = state();
    const prefs = model.overlay;
    for (const [id, field] of Object.entries(switches)) $(id).checked = prefs[field];
    for (const [id, field] of Object.entries(keys)) {
      $(id).textContent = editing === id ? '请按组合键…' : display(prefs[field]);
      $(id).setAttribute('aria-pressed', String(editing === id));
    }
    if (!desktop || !model.desktopReady) return;
    // Lit publishes the HCT roles on update. The native HUD uses those same
    // resolved colors, including high contrast and custom seeds.
    const theme = $('appTheme');
    await theme.updateComplete;
    const roles = ['surface', 'surface-container-high', 'on-surface', 'primary', 'on-primary', 'error', 'on-error', 'outline-variant'];
    const hud = Object.fromEntries(roles.map(role => [role, window.FlowstrapMonet.readComputedHex(theme, '--sys-' + role)]));
    const args = { prefs, theme: { ...model.theme, contrast: model.contrast, hud } };
    const next = JSON.stringify(args);
    if (next === lastSent) return;
    lastSent = next;
    void invoke('configure_overlay', args).catch(e => { lastSent = null; error(String(e)); });
  }
  function bind() {
    for (const [id, field] of Object.entries(switches)) {
      $(id).addEventListener('change', () => { state().overlay[field] = $(id).checked; dirty(); sync(); });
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
        const other = field === 'shortcut' ? 'saveShortcut' : 'shortcut';
        if (state().overlay[other] === chord) return error('菜单和回放不能使用相同快捷键');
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
    await listen('flowstrap:rejoin', e => rejoin(e.payload));
    await listen('flowstrap:overlay-rpc', e => rpc(e.payload));
    $('stopCapture').addEventListener('click', () => {
      void invoke('overlay_action', { action: 'stop' }).catch(e => error(String(e)));
    });
    await listen('flowstrap:capture', e => {
      const { recording, replay, monitor, message, encoder, pending, saving } = e.payload;
      $('stopCapture').hidden = !(recording || replay);
      const text = pending ? '正在准备采集…' : recording || replay ?
        [monitor ? '显示器' : '游戏窗口', encoder, recording && '录制中', saving ? '正在保存回放…' : replay && '自动缓冲中'].filter(Boolean).join(' · ') :
        message || '';
      if ($('captureInfo').textContent !== text) $('captureInfo').textContent = text;
    });
  }
  return { bind, events, sync };
}
