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
let draft = { busy: false };

function tip(text, error = false) {
  $('tip').textContent = text;
  $('tip').classList.toggle('error', error);
}

function message() {
  return (draft.target ? `@${draft.target.name} ` : '') + input.value.trim();
}

function composer() {
  $('mention').hidden = !draft.target;
  $('who').textContent = draft.target ? `回复 ${draft.target.name}` : '';
  const length = Array.from(message()).length;
  $('count').textContent = `${length} / 20`;
  $('count').classList.toggle('over', length > 20);
  $('send').disabled = input.readOnly = draft.busy;
  $('clear').disabled = draft.busy;
  if (draft.busy) tip('发送中…');
  else if (length > 20) tip('内容超过 20 个字', true);
  else tip(draft.target || input.value.trim() ? 'Enter 发送' : '点击弹幕回复');
}

function select(line) {
  if (!view?.replying || draft.busy) return;
  draft.target = draft.target?.seq === line?.seq ? null : line;
  for (const row of list.querySelectorAll('button')) {
    row.setAttribute('aria-pressed', String(Number(row.dataset.seq) === draft.target?.seq));
  }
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
    }).catch(() => { /* Leave the initial in place. */ });
  }
}, { root: list });

function makeRow(line) {
  const interactive = view.replying && !line.own;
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

function renderLines(reset) {
  const newest = Number(list.lastElementChild?.dataset.seq || 0);
  const follow = reset || !view.replying || list.scrollHeight - list.scrollTop - list.clientHeight < 18;
  if (reset) { faces.disconnect(); list.replaceChildren(); }
  const oldest = view.lines[0]?.seq ?? Infinity;
  while (list.firstElementChild && Number(list.firstElementChild.dataset.seq) < oldest) {
    const avatar = list.firstElementChild.querySelector('m3e-avatar');
    if (avatar) faces.unobserve(avatar);
    list.firstElementChild.remove();
  }
  for (const line of view.lines) {
    if (!reset && line.seq <= newest) continue;
    const row = makeRow(line);
    if (!reset && follow) row.classList.add('incoming');
    if (!follow) unread++;
    list.append(row);
  }
  if (follow) catchUp();
  else if (unread) {
    $('unread').textContent = `${unread} 条新弹幕`;
    $('unread').hidden = false;
  }
}

// Keep the newest message pinned while the available height changes, but
// never pull a streamer away from a message they scrolled back to read.
new ResizeObserver(() => {
  if (view && (!view.replying || chat.getAnimations().length)) catchUp();
}).observe(list);

async function paint(next) {
  const changed = next?.epoch !== view?.epoch || next?.draftId !== view?.draftId;
  const rebuild = changed || next?.avatars !== view?.avatars;
  if (view?.replying && changed) {
    input.blur();
    composing = false;
    draft.text = input.value;
    draft.selection = [input.selectionStart, input.selectionEnd];
  }
  view = next;
  if (!view) {
    chat.hidden = true;
    faces.disconnect();
    list.replaceChildren();
    input.disabled = true;
    input.value = $('who').textContent = '';
    return;
  }
  if (draft.id !== view.draftId) draft = { id: view.draftId, busy: false };
  const key = JSON.stringify(view.theme);
  if (key !== themeKey) {
    await applyOverlayTheme(view.theme);
    themeKey = key;
  }
  const [top, height] = view.compact ?? [0, 100];
  chat.style.setProperty('--read-top', `${top}%`);
  chat.style.setProperty('--read-height', `${height}%`);
  chat.style.setProperty('--panel-opacity', String(view.opacity / 100));
  chat.classList.toggle('no-avatars', !view.avatars);
  chat.toggleAttribute('data-open', view.replying);
  $('compose').inert = $('compose').hidden = !view.replying;
  $('exit').hidden = input.disabled = !view.replying;
  $('hint').hidden = view.replying;
  const chord = view.shortcut?.replaceAll('+', ' + ');
  $('keyHint').hidden = !chord;
  $('keyHint').textContent = chord || '';
  $('keyLabel').textContent = chord ? '回复' : '快捷键不可用';
  $('exitHint').textContent = chord ? `${chord} / Esc 返回游戏` : 'Esc 返回游戏';
  if (changed) {
    input.value = draft.text || '';
    composer();
  }
  chat.hidden = false;
  renderLines(rebuild);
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

$('compose').addEventListener('submit', async event => {
  event.preventDefault();
  if (!view?.replying || draft.busy || composing) return;
  const text = message(), epoch = view.epoch;
  if (!input.value.trim() || Array.from(text).length > 20) {
    tip(!input.value.trim() ? '请输入弹幕' : '内容超过 20 个字', true);
    input.focus();
    return;
  }
  const sent = draft;
  sent.busy = true;
  composer();
  try {
    await invoke('chat_send', { epoch, text });
    if (sent !== draft) return;
    sent.busy = false;
    sent.target = sent.selection = null;
    sent.text = input.value = '';
    list.querySelector('[aria-pressed="true"]')?.setAttribute('aria-pressed', 'false');
    composer();
    // A delayed acknowledgement must not close a newly reopened editor.
    if (view?.epoch === epoch) {
      tip('已发送');
      leave();
    }
  } catch (error) {
    if (sent !== draft) return;
    sent.busy = false;
    if (!view?.replying) return;
    composer();
    tip(String(error), true);
    if (view.epoch === epoch) input.focus();
  }
});

input.addEventListener('input', composer);
input.addEventListener('compositionstart', () => { composing = true; });
input.addEventListener('compositionend', () => { composing = false; });
document.addEventListener('keydown', event => {
  if (event.isComposing || composing || event.keyCode === 229 || !view?.replying) return;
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
