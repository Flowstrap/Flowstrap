import { chatPhases } from './overlay-controls.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { confirm } from '@tauri-apps/plugin-dialog';

const $ = name => document.getElementById(`rb${name}`);
const PRESET_RELAY_PROCS = [
  'RobloxPlayerLauncher.exe',
  'RobloxStudioBeta.exe',
  'msedgewebview2.exe',
  'RobloxPlayerBeta.exe',
];
const CUSTOM_RELAY_VALUE = '__custom__';
const INDEPENDENT_ACCOUNT = '__independent__';
const RELAY_PROC_RE = /^[A-Za-z0-9._-]{1,60}\.exe$/i;

const labels = {
  friend_request_received: '收到好友申请',
  friend_request_sent: '已发送好友申请',
  friend_request_accepted: '已自动同意好友申请',
  friend_request_exists: '已是好友或申请已存在',
  friend_request_failed: '好友申请发送失败',
};

export async function bindLinker(desktop, { getLaunchAccounts = () => [], onLinkChange = () => {} } = {}) {
  let saved, running = false, busy = false, revision = 0;
  const enabled = $('Enabled');
  const account = $('Account');
  const unavailable = '请在 Windows 桌面版使用 RB-Linker';
  const hint = (text, error = false) => {
    $('Hint').classList.toggle('is-error', error);
    $('Hint').textContent = text;
  };
  function expand(open) {
    $('Settings').hidden = !open;
    $('Edit').setAttribute('aria-expanded', String(open));
    $('Edit').textContent = open ? '收起' : '配置';
  }
  function syncRelayUi() {
    const isRelay = $('NetMode').value === 'relay';
    $('RelayRow').hidden = !isRelay;
    $('RelayCustomRow').hidden = !isRelay || $('RelayPreset').value !== CUSTOM_RELAY_VALUE;
  }
  function syncAccountUi() {
    const select = $('LinkedAccount');
    const row = $('AccountRow');
    if (!select || !row) return;
    const isLinked = select.value && select.value !== INDEPENDENT_ACCOUNT;
    row.hidden = Boolean(isLinked);
    const hintEl = $('LinkedAccountHint');
    if (hintEl) {
      hintEl.textContent = isLinked
        ? '已关联启动账号：RB-Linker 将直接监测该账号，启动器切换账号不会影响它。'
        : '默认使用 RB-Linker 独立凭据；也可选择监测主页保存的某个启动账号。';
    }
  }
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
  function refreshAccountOptions(preferredId) {
    const select = $('LinkedAccount');
    if (!select) return;
    const list = getLaunchAccounts() || [];
    const target = preferredId !== undefined
      ? (preferredId || INDEPENDENT_ACCOUNT)
      : (select.value || INDEPENDENT_ACCOUNT);
    const exists = target === INDEPENDENT_ACCOUNT || list.some(acc => acc.id === target);
    const arrow = select.querySelector('[slot="arrow"]');
    const opts = [
      makeOption('使用 RB-Linker 独立凭据（推荐）', INDEPENDENT_ACCOUNT, target === INDEPENDENT_ACCOUNT || !exists),
      ...list.map(acc => makeOption(`${acc.displayName || acc.username} (@${acc.username})`, acc.id, acc.id === target))
    ];
    select.replaceChildren(...(arrow ? [arrow, ...opts] : opts));
    select.value = exists ? target : INDEPENDENT_ACCOUNT;
    syncAccountUi();
  }
  function controls() {
    enabled.checked = running;
    enabled.toggleAttribute('disabled', busy || !saved);
    for (const id of ['Room', 'Account', 'Accept', 'Reply', 'NetMode', 'RelayPreset', 'RelayCustom', 'LinkedAccount', 'Save', 'Forget']) {
      $(id)?.toggleAttribute('disabled', busy || !saved || running);
    }
  }
  function renderConfig(result) {
    saved = result;
    $('Room').value = result.config.biliRoomId || '';
    account.value = '';
    account.placeholder = result.hasAccount ? '已保存，留空保留' : '.ROBLOSECURITY';
    $('Forget').hidden = !result.hasAccount && !result.linkedAccountId;
    $('Accept').checked = result.config.autoAccept;
    $('Reply').checked = result.config.sendFeedback;
    refreshAccountOptions(result.linkedAccountId || '');
    const mode = ['system', 'direct', 'relay'].includes(result.config.robloxNetworkMode)
      ? result.config.robloxNetworkMode
      : 'system';
    $('NetMode').value = mode;
    const proc = (result.config.relayProcessName || PRESET_RELAY_PROCS[0]).trim();
    const matched = PRESET_RELAY_PROCS.find(item => item.toLowerCase() === proc.toLowerCase());
    if (matched) {
      $('RelayPreset').value = matched;
      $('RelayCustom').value = '';
    } else {
      $('RelayPreset').value = CUSTOM_RELAY_VALUE;
      $('RelayCustom').value = proc;
    }
    syncRelayUi();
    controls();
    onLinkChange(result.linkedAccountId || '');
  }
  function resetQr() {
    $('Login').hidden = true;
    $('Qr').removeAttribute('src');
  }
  async function refresh() {
    const request = ++revision;
    const status = await invoke('rb_linker_status');
    if (request !== revision) return;
    const changed = running !== status.running;
    running = status.running;
    controls();
    if (changed) hint(running ? '停止联动后可更改配置。' : '配置已保留。');
    // Login, room and Roblox checks are independent. In particular, a bad
    // room number shouldn't tell the user to scan the same account again.
    $('Verified').hidden = !status.biliVerified;
    const connected = running && status.bilibili === '已连接';
    const chatState = $('ChatState');
    const issue = running && status.chatPhase === 'live' && status.chatIssue;
    const chatText = !running ? '等待启动 RB-Linker' : issue || chatPhases[status.chatPhase] || '等待直播间连接';
    if (chatState.textContent !== chatText) chatState.textContent = chatText;
    chatState.classList.toggle('is-error', Boolean(issue));
    chatState.classList.toggle('is-ok', !issue && running && status.chatPhase === 'live');
    const label = $('Status');
    label.classList.toggle('is-error', Boolean(status.error || status.biliError));
    label.classList.toggle('is-ok', connected && status.roblox === '已连接');
    let message = status.error;
    if (!message && !running) message = saved?.hasAccount ? `未启动 · 直播间 ${saved.config.biliRoomId}` : '未启动 · 请先配置账号';
    if (!message && !status.biliVerified) message = `B 站：${status.bilibili}`;
    if (!message) message = `直播间：${status.bilibili} · Roblox：${status.roblox}`;
    if (label.textContent !== message) label.textContent = message;
    const relayState = $('RelayState');
    if (running && status.relayActive && status.relayProcess) {
      relayState.hidden = false;
      relayState.classList.toggle('is-ok', Boolean(status.relayIntercepted));
      relayState.textContent = status.relayIntercepted
        ? `转发层：${status.relayProcess} · 已由加速器接管`
        : `转发层：${status.relayProcess} · 未检测到加速器接管（已按直连发送）`;
    } else {
      relayState.hidden = true;
      relayState.classList.remove('is-ok');
    }
    $('Counts').hidden = !connected;
    if (connected) $('Counts').textContent = `已发送 ${status.sent} · 已同意 ${status.accepted} · 排队 ${status.queued}`;
    if (!status.hasQr) return resetQr();
    const url = await invoke('rb_linker_qr');
    if (request !== revision) return;
    if (!url?.startsWith('data:image/svg+xml;base64,')) return resetQr();
    $('Qr').src = url;
    $('Login').hidden = false;
  }
  function failure(error) {
    resetQr();
    $('ChatState').textContent = '无法读取联动状态';
    $('Verified').hidden = $('Counts').hidden = $('RelayState').hidden = true;
    $('Status').classList.remove('is-ok');
    $('Status').classList.add('is-error');
    $('Status').textContent = String(error);
  }
  function selectedRelayProcess() {
    if ($('RelayPreset').value === CUSTOM_RELAY_VALUE) {
      return $('RelayCustom').value.trim();
    }
    return $('RelayPreset').value || PRESET_RELAY_PROCS[0];
  }
  async function save() {
    const room = $('Room').value.trim();
    if (!/^[1-9]\d*$/.test(room) || !Number.isSafeInteger(Number(room))) throw new Error('请输入有效的直播间号');
    const selectedLink = $('LinkedAccount')?.value || INDEPENDENT_ACCOUNT;
    const linkedAccountId = selectedLink === INDEPENDENT_ACCOUNT ? '' : selectedLink;
    if (!linkedAccountId && !saved.hasAccount && !account.value.trim()) throw new Error('请填写自己的 Roblox 登录凭据，或选择要监测的启动账号');
    const robloxNetworkMode = $('NetMode').value || 'system';
    const relayProcessName = selectedRelayProcess();
    if (robloxNetworkMode === 'relay') {
      if (!RELAY_PROC_RE.test(relayProcessName) || relayProcessName.includes('..')) {
        throw new Error('请输入有效的转发进程名（仅含字母、数字、点、下划线或连字符，以 .exe 结尾）');
      }
    }
    const config = {
      ...saved.config,
      biliRoomId: Number(room),
      autoAccept: $('Accept').checked,
      sendFeedback: $('Reply').checked,
      robloxNetworkMode,
      relayProcessName: relayProcessName || saved.config.relayProcessName || PRESET_RELAY_PROCS[0],
    };
    const prevLink = saved.linkedAccountId || '';
    // Blank = retain. Neither the launcher model nor localStorage contains a credential.
    if (account.value.trim() || linkedAccountId !== prevLink || JSON.stringify(config) !== JSON.stringify(saved.config)) {
      renderConfig(await invoke('rb_linker_save_config', {
        config,
        account: linkedAccountId ? null : (account.value.trim() || null),
        linkedAccountId
      }));
    }
    hint('联动配置已保存。');
  }
  async function action(run) {
    if (busy) return;
    busy = true;
    controls();
    try {
      await run();
      await refresh();
    } catch (error) {
      expand(true);
      hint(String(error?.message || error), true);
    } finally {
      busy = false;
      controls();
    }
  }
  $('Edit').addEventListener('click', () => expand($('Settings').hidden));
  $('NetMode').addEventListener('change', syncRelayUi);
  $('RelayPreset').addEventListener('change', syncRelayUi);
  $('LinkedAccount')?.addEventListener('change', syncAccountUi);
  controls();
  if (!desktop) {
    hint(unavailable);
    return { refreshAccounts: () => refreshAccountOptions(), getLinkedAccountId: () => '' };
  }
  enabled.addEventListener('change', () => {
    const start = enabled.checked;
    void action(async () => {
      if (start) {
        await save();
        await invoke('rb_linker_start');
        expand(false);
      } else {
        resetQr();
        await invoke('rb_linker_stop');
      }
    });
  });
  $('Save').addEventListener('click', () => action(save));
  $('Forget').addEventListener('click', () => action(async () => {
    if (!await confirm('清除此设备保存的 B 站和 Roblox 登录信息？直播间号和联动设置将保留。', { title: 'RB-Linker', kind: 'warning' })) return;
    await invoke('rb_linker_logout');
    renderConfig(await invoke('rb_linker_get_config'));
    $('Last').hidden = true;
    hint('已清除本机登录信息。');
  }));
  try {
    await listen('rb-linker-event', ({ payload }) => {
      if (!Object.hasOwn(labels, payload.type)) return;
      $('Last').textContent = `${labels[payload.type]} · ${payload.roblox_username || payload.roblox_input || payload.roblox_id}`;
      $('Last').hidden = false;
    });
    await listen('rb-linker-status', () => refresh().catch(failure));
    renderConfig(await invoke('rb_linker_get_config'));
    await refresh();
  } catch (error) { failure(error); }
  return {
    refreshAccounts: () => refreshAccountOptions(saved?.linkedAccountId || ''),
    getLinkedAccountId: () => saved?.linkedAccountId || ''
  };
}
