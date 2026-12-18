import "./release-guard.js";
import '@m3e/web/theme';
import '@m3e/web/button';
import '@m3e/web/button-group';
import '@m3e/web/shape';
import '@m3e/web/icon-button';
import '@m3e/web/switch';
import '@m3e/web/slider';
import './icons.js';
import './monet.js';
import { createLayoutEditor } from './overlay-layout.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

const $ = id => document.getElementById(id);
const desktop = Boolean(window.__TAURI_INTERNALS__);
const { hydrate, svg } = window.FlowstrapIcons;
hydrate();
let room, mixer, lastCaptureMessage, feedbackTimer, updateId = 0;
let visible = false;
let autoReplay = true;
const formatKey = value => value.replaceAll('+', ' + ');
const drawer = $('drawer');
const layoutEditor = createLayoutEditor({ desktop, feedback, resetFeedback });
// Windows clips and moves the native WebView as a single unit. Only the
// standalone browser preview needs to move the dialog inside the viewport.
document.documentElement.classList.toggle('native-sheet', desktop);
function resetFeedback() {
  clearTimeout(feedbackTimer);
  $('feedback').removeAttribute('data-error');
  $('feedback').removeAttribute('data-notice');
  $('feedback').textContent = desktop ? '按 Esc 返回游戏' : '请在 Windows 桌面版中使用';
  $('copy').querySelector('.ico').innerHTML = svg('link');
}
function feedback(text, error = false) {
  clearTimeout(feedbackTimer);
  $('feedback').textContent = String(text?.message || text);
  $('feedback').toggleAttribute('data-error', error);
  $('feedback').toggleAttribute('data-notice', true);
  feedbackTimer = setTimeout(resetFeedback, error ? 6500 : 3200);
}
const fail = error => feedback(error, true);
function action(action, job = null) {
  return invoke('overlay_action', { action, job }).catch(fail);
}
function renderCapture(status = {}) {
  const { recording, replay, encoder, pending, monitor, seconds = 0, saving, message } = status;
  $('recordLabel').textContent = recording ? '停止录制' : '开始录制';
  $('record').querySelector('.ico').innerHTML = svg(recording ? 'stop' : 'record');
  $('record').setAttribute('aria-pressed', String(Boolean(recording)));
  $('record').disabled = !desktop;
  $('saveLabel').textContent = saving ? '正在保存…' : '保存最近 30 秒';
  $('save').disabled = !desktop || !replay || pending || !seconds || saving;
  $('saveChord').hidden = !replay;
  $('replayStatus').textContent = !autoReplay ? '自动回放已在「集成」中关闭' :
    !replay ? (message || '本次游戏已停止回放') :
    pending || !seconds ? '正在缓冲回放…' :
    seconds < 29 ? `可保存最近 ${seconds} 秒` : '即时回放已就绪';
  $('encoder').textContent = pending ? '正在准备采集…' : encoder ? `${monitor ? '显示器' : '窗口'} · ${encoder}` : '';
  if (visible && message && message !== lastCaptureMessage) feedback(message, !message.startsWith('已保存') && !message.startsWith('正在'));
  if (visible) lastCaptureMessage = message;
}
function render({ theme, prefs, layout, room: current, rpc, rpcAvailable, tracking, capture }) {
  layoutEditor.update(layout);
  autoReplay = prefs?.autoReplay !== false;
  if (theme?.color) {
    for (const key of ['scheme', 'color', 'variant', 'contrast']) $('appTheme').setAttribute(key, theme[key] || 'standard');
    $('appTheme').setAttribute('motion', theme.expressiveMotion ? 'expressive' : 'standard');
    window.FlowstrapMonet.apply(theme.color, theme.scheme, theme.variant, false);
  }
  if (current?.jobId !== room?.jobId) details(false);
  room = current;
  $('details').hidden = !room;
  $('roomActions').hidden = !room?.link;
  $('experience').textContent = $('experience').title = room?.title || 'Roblox Player';
  $('region').textContent = !tracking ? '在「集成」开启活动追踪以识别房间' : !room ? '等待加入服务器' :
    [room.region, room.link ? '公开服务器' : '非公开服务器'].filter(Boolean).join(' · ');
  $('place').textContent = room?.placeId || '—';
  $('job').textContent = room?.jobId || '—';
  $('copy').disabled = $('rejoin').disabled = !room?.link;
  $('rpc').checked = Boolean(rpc);
  $('rpc').toggleAttribute('disabled', !tracking || !rpcAvailable);
  $('rpcHint').textContent = !tracking ? '请先开启活动追踪' : !rpcAvailable ? '请在集成中填写 Application ID' : rpc ? '正在共享游戏状态' : '未共享游戏状态';
  if (prefs) {
    $('saveChord').textContent = formatKey(prefs.saveShortcut);
  }
  renderCapture(capture);
}
async function refresh() {
  const ticket = ++updateId;
  const data = await invoke('overlay_snapshot');
  if (ticket === updateId) render(data);
}

// Coalesce slider writes without queuing stale levels behind the IPC round trip.
let requested = {}, writing = false;
async function audio(change = {}) {
  Object.assign(requested, change);
  if (writing) return;
  writing = true;
  try {
    do {
      const args = requested;
      requested = {};
      mixer = await invoke('overlay_audio', args);
      if (!visible) return;
      $('mute').disabled = $('volume').disabled = false;
      $('mute').setAttribute('aria-pressed', String(mixer.muted));
      $('mute').setAttribute('aria-label', mixer.muted ? '取消静音' : '静音 Roblox');
      $('mute').querySelector('.ico').innerHTML = svg(mixer.muted ? 'muted' : 'volume');
      if (requested.volume === undefined) {
        $('volumeThumb').value = mixer.volume;
        $('percent').textContent = `${mixer.volume}%`;
      }
    } while (Object.keys(requested).length);
  } catch (error) {
    $('mute').disabled = $('volume').disabled = true;
    $('percent').textContent = '—';
    if (visible) fail(error);
  } finally { writing = false; }
}

function details(expanded) {
  $('details').setAttribute('aria-expanded', String(expanded));
  $('roomIds').hidden = !expanded;
}
$('details').addEventListener('click', () => details($('roomIds').hidden));
function requestClose() {
  if (!visible) return;
  if (desktop) void action('close');
  else void leave();
}
$('close').addEventListener('click', requestClose);
drawer.addEventListener('cancel', event => {
  event.preventDefault();
  requestClose();
});
$('copy').addEventListener('click', async () => {
  if (!room?.link) return;
  try {
    await navigator.clipboard.writeText(room.link);
    $('copy').querySelector('.ico').innerHTML = svg('check');
    feedback('已复制当前房间的直连链接');
  } catch { fail('无法写入剪贴板，请重试'); }
});
$('rejoin').addEventListener('click', () => { if (room?.link) void action('rejoin', room.jobId); });
$('rpc').addEventListener('change', () => { $('rpc').checked = !$('rpc').checked; void action('rpc'); });
$('mute').addEventListener('click', () => audio({ muted: !mixer.muted }));
$('volume').addEventListener('input', () => {
  const volume = Math.round(Number($('volumeThumb').value));
  $('percent').textContent = `${volume}%`;
  void audio({ volume });
});
for (const id of ['record', 'save']) $(id).addEventListener('click', () => action(id));

function enter() {
  if (visible || !drawer.open || drawer.hasAttribute('data-closing')) return;
  visible = true;
  drawer.setAttribute('data-shown', '');
  if (desktop) void audio();
}

async function leave() {
  if (drawer.hasAttribute('data-closing')) return;
  visible = false;
  requested = {};
  ++updateId;
  clearTimeout(feedbackTimer);
  drawer.setAttribute('data-closing', '');
  // Don't expose the controller background during the native exit slide.
  // Rust destroys this WebView after its last frame, even if JS is suspended.
  if (desktop) return;
  drawer.removeAttribute('data-shown');
  const slide = drawer.getAnimations().filter(a => a.transitionProperty === 'transform');
  await Promise.allSettled(slide.map(a => a.finished));
  drawer.close();
}

async function init() {
  if (desktop) {
    await listen('flowstrap:overlay-open', enter);
    await listen('flowstrap:overlay-close', leave);
    await listen('flowstrap:overlay-update', () => refresh().catch(fail));
    // The encoder can finish starting between the initial snapshot and the
    // native slide-in. Keep the controls current even before the first paint.
    await listen('flowstrap:capture', e => renderCapture(e.payload));
    await refresh();
  } else render({});
  resetFeedback();
  await $('appTheme').updateComplete;
  drawer.showModal();
  // Lay out the first frame while the HWND is still hidden. A hidden WebView2
  // may suspend rAF, so the ready handshake never waits for a paint callback.
  drawer.getBoundingClientRect();
  if (desktop) await invoke('overlay_action', { action: 'ready' });
  else enter();
}
init().catch(error => {
  fail(error);
  if (desktop) void action('dismissed');
});
