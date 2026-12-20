// The native picker and the location record live outside imported/exported settings.
// A web preview cannot supply a path or opt the user into a migration.
export function createRobloxStorage({ desktop, call, notify, busy, onMoved }) {
  const $ = id => document.getElementById(id);
  const change = $('changeGameFolder');
  const reset = $('resetGameFolder');
  const retry = $('retryGameFolder');
  const path = $('gameFolderPath');
  const size = $('gameFolderSize');
  const status = $('gameFolderStatus');
  const dialog = $('gameMoveDialog');
  const cancel = $('cancelGameMove');
  let moving = false, revision = 0;

  function message(text, error = false) {
    status.textContent = text;
    status.classList.toggle('is-error', error);
    status.hidden = !text;
  }

  function display(info) {
    if (info.unavailable) {
      path.textContent = '安装位置不可用';
      change.disabled = size.hidden = true;
      retry.hidden = reset.hidden = false;
      message(info.warning, true);
      return;
    }
    path.textContent = info.path;
    const gb = info.bytes / (1024 ** 3);
    const amount = gb >= 1 ? `${gb.toFixed(2)} GB` : `${Math.ceil(info.bytes / (1024 ** 2))} MB`;
    size.textContent = `${info.custom ? '自定义' : '默认'} · ${amount}`;
    size.hidden = false;
    reset.hidden = !info.custom;
    change.disabled = false;
    retry.hidden = true;
    message(info.warning, Boolean(info.warning));
  }

  async function refresh() {
    if (!desktop || moving) return;
    const request = ++revision;
    try {
      const info = await call('roblox_storage');
      if (request === revision) display(info);
    } catch (error) {
      if (request !== revision) return;
      path.textContent = '无法读取安装位置';
      change.disabled = reset.hidden = size.hidden = true;
      retry.hidden = false;
      message(String(error?.message || error), true);
    }
  }

  function progress({ percent, label }) {
    if (!moving || !Number.isFinite(percent)) return;
    $('gameMoveStep').textContent = label;
    $('gameMovePercent').textContent = `${percent}%`;
    $('gameMoveProgress').value = percent;
    cancel.hidden = percent >= 89;
    if (!dialog.open) dialog.showModal();
  }

  async function relocate(useDefault) {
    if (moving) return;
    const reason = busy();
    if (reason) return notify(reason, 'alert');
    moving = change.disabled = reset.disabled = true;
    cancel.disabled = false;
    cancel.textContent = '取消迁移';
    revision++;
    const lastStatus = status.textContent;
    const hadError = status.classList.contains('is-error');
    message('正在准备更改安装位置…');
    try {
      const result = await call('relocate_roblox', { reset: useDefault });
      if (!result) return message(lastStatus, hadError);
      display(result);
      message(result.warning || '安装位置已更新，后续下载和更新将使用此目录。', Boolean(result.warning));
      notify(result.warning || 'Roblox 安装位置已更新', result.warning ? 'alert' : 'checkCircle');
      onMoved();
    } catch (error) {
      message(String(error?.message || error), true);
    } finally {
      if (dialog.open) dialog.close();
      moving = reset.disabled = false;
      change.disabled = !retry.hidden;
    }
  }

  cancel.addEventListener('click', async () => {
    if (!moving || cancel.disabled) return;
    cancel.disabled = true;
    cancel.textContent = '正在取消…';
    try {
      await call('cancel_roblox_move');
    } catch (error) {
      if (moving) message(String(error?.message || error), true);
    }
  });
  dialog.addEventListener('cancel', event => event.preventDefault());
  change.addEventListener('click', () => void relocate(false));
  reset.addEventListener('click', () => void relocate(true));
  retry.addEventListener('click', () => void refresh());
  if (!desktop) path.textContent = '请在 Windows 桌面版中设置';
  return { refresh, progress };
}
