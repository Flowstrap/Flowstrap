import './i18n.js';
import './release-guard.js';
import '@m3e/web/theme';
import '@m3e/web/icon-button';
import '@m3e/web/avatar';
import '@m3e/web/button';
import '@m3e/web/shape';
import './icons.js';
import './monet.js';
import { applyOverlayTheme } from './overlay-controls.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

const $ = id => document.getElementById(id);
const chat = $('chat'), input = $('msg'), list = $('list');
let view, themeKey, unread = 0, composing = false;
// One in-memory draft per live broadcast, never persisted or shared with main.
// A view epoch authorizes an individual interaction, not the lifetime of a draft.
let draft = {}, wakeSend;

function tip(text, error = false) {
  $('tip').textContent = text;
  $('tip').classList.toggle('error', error);
}

function message() {
  return (draft.target ? `@${draft.target.name} ` : '') + input.value.trim();
}

function composer() {
  clearTimeout(wakeSend);
  if (!view?.replying) return;
  const remaining = (draft.nextSend || 0) - performance.now();
  const seconds = Math.max(0, Math.ceil(remaining / 1000));
  const length = Array.from(message()).length;
  $('count').textContent = `${length} / 20`;
  $('count').classList.toggle('over', length > 20);
  $('send').disabled = !!draft.pending || seconds > 0;
  $('wait').hidden = !seconds;
  $('wait').textContent = seconds ? `${seconds}s` : '';
  $('send').setAttribute('aria-label', seconds ? `${seconds} 秒后可发送` : '发送弹幕');
  $('recover').hidden = !draft.failed;
  $('exitHint').hidden = !!draft.failed;
  if (seconds) wakeSend = setTimeout(composer, remaining - (seconds - 1) * 1000 + 1);
  if (draft.pending) tip('发送中…');
  else if (draft.error) tip(draft.error, true);
  else if (length > 20) tip('内容超过 20 个字', true);
  else if (seconds) tip(input.value.trim() ? '稍后可发送' : '已发送');
  else tip(draft.target || input.value.trim() ? 'Enter 发送' : '点击弹幕回复');
}

function syncTarget() {
  $('mention').hidden = !view?.replying || !draft.target;
  $('who').textContent = $('mention').hidden ? '' : `回复 ${draft.target.name}`;
  list.querySelector('[aria-pressed="true"]')?.setAttribute('aria-pressed', 'false');
  if (draft.target) list.querySelector(`[data-seq="${draft.target.seq}"]`)?.setAttribute('aria-pressed', 'true');
}

function select(line) {
  if (!view?.replying) return;
  draft.target = draft.target?.seq === line?.seq ? null : line;
  draft.error = null;
  syncTarget();
  composer();
  input.focus({ preventScroll: true });
}

// Request only visible rows, by sequence number. The backend resolves the
// speaker in this broadcast and shares one image across their recent lines.
const faces = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    const avatar = entry.target;
    faces.unobserve(avatar);
    if (!avatar.isConnected || !view?.avatars) continue;
    const epoch = view.epoch, seq = Number(avatar.closest('.row').dataset.seq);
    void invoke('chat_avatar', { epoch, seq }).then(async src => {
      if (!/^data:image\/(webp|jpeg|png);base64,/.test(src)) return;
      const image = new Image(32, 32);
      image.alt = '';
      image.draggable = false;
      image.src = src;
      await image.decode();
      if (avatar.isConnected && epoch === view?.epoch) avatar.replaceChildren(image);
    }).catch(() => { /* Leave the initial in place. */ }).finally(() => {
      // The native side discards avatar results for an expired interaction.
      if (avatar.isConnected && view?.avatars && epoch !== view.epoch && !avatar.firstElementChild) {
        faces.observe(avatar);
      }
    });
  }
}, { root: list });

function makeRow(line) {
  const interactive = !line.own;
  const row = document.createElement(interactive ? 'button' : 'div');
  row.className = line.own ? 'row own' : 'row';
  row.dataset.seq = String(line.seq);
  if (view.avatars) {
    const avatar = document.createElement('m3e-avatar');
    avatar.setAttribute('aria-hidden', 'true');
    avatar.textContent = Array.from(line.name)[0] || '观';
    row.append(avatar);
    faces.observe(avatar);
  }
  const copy = document.createElement('span');
  copy.className = 'copy';
  const author = document.createElement('span');
  author.className = 'author';
  const name = document.createElement('bdi');
  name.textContent = line.name;
  author.append(name);
  if (line.own || line.moderator) {
    const badge = document.createElement('span');
    badge.className = 'badge';
    badge.textContent = line.own ? '主播' : '房管';
    author.append(badge);
  }
  const text = document.createElement('span');
  text.className = 'message';
  text.textContent = line.text;
  copy.append(author, text);
  row.append(copy);
  if (interactive) {
    row.type = 'button';
    row.setAttribute('aria-pressed', String(draft.target?.seq === line.seq));
    row.addEventListener('click', () => select(line));
  }
  return row;
}

function catchUp() {
  unread = 0;
  $('unread').hidden = true;
  list.scrollTop = list.scrollHeight;
}

function nearBottom() {
  return list.scrollHeight - list.scrollTop - list.clientHeight < 18;
}

// Sequences are stable across interaction epochs. Keep overlapping rows (and
// decoded faces) mounted when switching between the compact and history slices.
function renderLines(reset, switched) {
  const follow = reset || switched || !view.replying || nearBottom();
  if (reset) { faces.disconnect(); list.replaceChildren(); }
  const oldest = view.lines[0]?.seq ?? Infinity;
  while (list.firstElementChild && Number(list.firstElementChild.dataset.seq) < oldest) {
    const avatar = list.firstElementChild.querySelector('m3e-avatar');
    if (avatar) faces.unobserve(avatar);
    list.firstElementChild.remove();
  }
  const first = Number(list.firstElementChild?.dataset.seq ?? Infinity);
  const last = Number(list.lastElementChild?.dataset.seq ?? -1);
  const history = document.createDocumentFragment(), incoming = document.createDocumentFragment();
  for (const line of view.lines) {
    if (line.seq >= first && line.seq <= last) continue;
    const row = makeRow(line);
    if (line.seq < first && first !== Infinity) {
      history.append(row);
    } else {
      if (!reset && !switched && follow) row.classList.add('incoming');
      if (!follow) unread++;
      incoming.append(row);
    }
  }
  if (history.childElementCount) list.prepend(history);
  if (incoming.childElementCount) list.append(incoming);
  if (follow) catchUp();
  else if (unread) {
    $('unread').textContent = `${unread} 条新弹幕`;
    $('unread').hidden = false;
  }
}

async function paint(next) {
  const changed = next?.epoch !== view?.epoch || next?.draftId !== view?.draftId || next?.replying !== view?.replying;
  const rebuild = next?.draftId !== view?.draftId || next?.avatars !== view?.avatars;
  const previous = view;
  if (view?.replying && changed) {
    input.blur();
    composing = false;
    draft.text = input.value;
    draft.selection = [input.selectionStart, input.selectionEnd];
  }
  view = next;
  if (!view) {
    clearTimeout(wakeSend);
    chat.hidden = true;
    faces.disconnect();
    list.replaceChildren();
    input.disabled = true;
    input.value = $('who').textContent = '';
    return;
  }
  if (draft.id !== view.draftId) draft = { id: view.draftId };
  const key = JSON.stringify(view.theme);
  // A normal socket update must not disturb the editor, IME or shortcut UI.
  if (!changed && !rebuild && previous.shortcut === view.shortcut
    && previous.opacity === view.opacity && previous.compactHeight === view.compactHeight
    && themeKey === key) {
    renderLines(false, false);
    return;
  }
  if (key !== themeKey) {
    await applyOverlayTheme(view.theme);
    themeKey = key;
  }
  chat.style.setProperty('--read-height', `${view.compactHeight ?? 100}%`);
  chat.style.setProperty('--panel-opacity', String(view.opacity / 100));
  chat.classList.toggle('no-avatars', !view.avatars);
  chat.toggleAttribute('data-open', view.replying);
  list.inert = $('compose').inert = $('compose').hidden = !view.replying;
  $('exit').hidden = input.disabled = !view.replying;
  $('hint').hidden = view.replying;
  const chord = view.shortcut?.replaceAll('+', ' + ');
  $('keyHint').hidden = !chord;
  $('keyHint').textContent = chord || '';
  $('keyLabel').textContent = chord ? '回复' : '快捷键不可用';
  $('exitHint').textContent = chord ? `${chord} / Esc 返回游戏` : 'Esc 返回游戏';
  if (changed) {
    input.value = view.replying ? draft.text || '' : '';
    syncTarget();
    composer();
  }
  chat.hidden = false;
  renderLines(rebuild, changed || previous?.compactHeight !== view.compactHeight);
  if (view.replying && changed) {
    input.focus({ preventScroll: true });
    if (draft.selection) input.setSelectionRange(...draft.selection);
  }
}

// Serial reads prevent an older IPC response from restoring a dismissed editor.
let dirty = false, reading = false;
async function refresh() {
  dirty = true;
  if (reading) return;
  reading = true;
  try {
    while (dirty) {
      dirty = false;
      const next = await invoke('chat_snapshot');
      if (!dirty) await paint(next);
    }
  } catch {
    await paint(null);
  } finally {
    reading = false;
  }
}

function leave() {
  if (!view?.replying) return;
  void invoke('chat_signal', { signal: 'leave', epoch: view.epoch }).catch(refresh);
}

function currentDraft() {
  return { text: input.value, target: draft.target, selection: [input.selectionStart, input.selectionEnd] };
}

function replaceDraft(value) {
  Object.assign(draft, value);
  if (!view?.replying) return;
  input.value = value.text;
  input.setSelectionRange(...value.selection);
  syncTarget();
}

$('compose').addEventListener('submit', async event => {
  event.preventDefault();
  if (!view?.replying || composing) return;
  input.focus({ preventScroll: true });
  if (draft.pending || performance.now() < (draft.nextSend || 0)) return;
  const text = message(), epoch = view.epoch;
  if (!input.value.trim() || Array.from(text).length > 20) {
    tip(!input.value.trim() ? '请输入弹幕' : '内容超过 20 个字', true);
    return;
  }
  // Detach the submitted draft immediately. An acknowledgement, even after a
  // click back to Player, must never clear the next line or reclaim focus.
  const session = draft, sent = currentDraft();
  const nextSend = performance.now() + (view.sendIntervalMs || 0);
  draft.pending = true;
  draft.error = null;
  replaceDraft({ text: '', target: null, selection: [0, 0] });
  composer();
  try {
    await invoke('chat_send', { epoch, text });
    if (draft !== session) return;
    draft.nextSend = nextSend;
  } catch (error) {
    if (draft !== session) return;
    draft.error = error instanceof Error ? error.message : String(error);
    if (composing || draft.target || (view?.replying ? input.value : draft.text)) draft.failed = sent;
    else replaceDraft(sent);
  } finally {
    if (draft === session) {
      draft.pending = false;
      composer();
    }
  }
});

$('recover').addEventListener('click', () => {
  if (!view?.replying || !draft.failed || draft.pending || composing) return;
  const previous = currentDraft();
  replaceDraft(draft.failed);
  draft.failed = previous.text || previous.target ? previous : null;
  draft.error = null;
  composer();
  input.focus({ preventScroll: true });
});
input.addEventListener('input', () => { draft.error = null; composer(); });
input.addEventListener('compositionstart', () => { composing = true; });
input.addEventListener('compositionend', () => { composing = false; });
document.addEventListener('keydown', event => {
  if (event.isComposing || composing || event.keyCode === 229 || !view?.replying) return;
  if (event.key === 'Enter' && event.repeat) event.preventDefault();
  if (event.key === 'Escape') { event.preventDefault(); leave(); }
});
$('send').addEventListener('click', () => $('compose').requestSubmit());
$('exit').addEventListener('click', leave);
$('clear').addEventListener('click', () => select(null));
$('unread').addEventListener('click', catchUp);
list.addEventListener('scroll', () => {
  if (unread && list.scrollHeight - list.scrollTop - list.clientHeight < 8) catchUp();
});

async function init() {
  window.FlowstrapIcons.hydrate();
  await listen('flowstrap:chat-update', refresh);
  await $('appTheme').updateComplete;
  await invoke('chat_signal', { signal: 'ready' });
}
if (window.__TAURI_INTERNALS__) void init();
