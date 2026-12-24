const $ = id => document.getElementById(id);
const validAvatarUrl = src => typeof src === 'string' && /^data:image\/png;base64,[A-Za-z0-9+/=]+$/.test(src);
const statusLabels = {
  valid: '有效',
  expired: '已失效',
  error: '检查失败'
};
const message = error => String(error?.message || error);

function formatRelativeTime(iso) {
  if (!iso) return '';
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return '';
  try {
    return new Date(ts).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' });
  } catch {
    return '';
  }
}

export function createAccountsManager({ call, isTauri, showSnackbar, confirmAction, escapeHTML: esc, svgIcon, onChange }) {
  let accounts = [];
  let selectedId = null; // null = use Roblox client's current signed-in session
  let busy = false;
  let editingId = null;

  const heroBtn = $('heroAccountBtn');
  const heroMenu = $('heroAccountMenu');
  const accountsDialog = $('accountsDialog');
  const addDialog = $('addAccountDialog');
  const editDialog = $('editAccountDialog');

  const getDefaultAccount = () => accounts.find(acc => acc.isDefault) || null;
  const getSelectedAccount = () => selectedId ? accounts.find(acc => acc.id === selectedId) || null : null;

  function notifyChange() {
    if (typeof onChange === 'function') onChange(getAccounts());
  }

  function getAccounts() {
    return accounts.map(acc => ({ ...acc }));
  }

  function getLaunchAccountId() {
    const selected = getSelectedAccount();
    return selected ? selected.id : null;
  }

  function avatarMarkup(acc, sizeClass = '') {
    const cls = `account-avatar${sizeClass ? ' ' + sizeClass : ''}`;
    if (acc && validAvatarUrl(acc.avatar)) {
      return `<img class="${cls}" src="${acc.avatar}" alt="" decoding="async" />`;
    }
    const label = acc ? (acc.displayName || acc.username || '?').trim().charAt(0).toUpperCase() : '';
    if (!acc) {
      return `<span class="${cls} is-fallback" aria-hidden="true">${svgIcon('user')}</span>`;
    }
    return `<span class="${cls} is-fallback" aria-hidden="true">${esc(label || '?')}</span>`;
  }

  function renderHero() {
    if (!heroBtn || !heroMenu) return;
    const current = getSelectedAccount();
    const label = current ? (current.displayName || current.username) : '客户端当前登录';
    const hasExpired = current?.status === 'expired';
    heroBtn.classList.toggle('is-expired', hasExpired);
    heroBtn.innerHTML = `
      <m3e-menu-trigger for="heroAccountMenu" class="hero-account-trigger">
        ${avatarMarkup(current, 'is-sm')}
        <span class="hero-account-copy">
          <span class="hero-account-caption">启动账号</span>
          <span class="hero-account-name">${esc(label)}</span>
        </span>
        ${hasExpired ? '<span class="hero-account-dot" aria-label="登录已失效"></span>' : ''}
        <span class="ico sm" aria-hidden="true">${svgIcon('chevronDown')}</span>
      </m3e-menu-trigger>
    `;

    const items = [];
    items.push(`<m3e-menu-item data-pick-account="" ${!current ? 'aria-current="true"' : ''}>
      <span class="ico sm" slot="icon" aria-hidden="true">${svgIcon(!current ? 'check' : 'user')}</span>
      使用客户端当前登录
    </m3e-menu-item>`);
    for (const acc of accounts) {
      const isSelected = current?.id === acc.id;
      const suffix = acc.status === 'expired' ? ' · 已失效' : acc.note ? ` · ${acc.note}` : '';
      items.push(`<m3e-menu-item data-pick-account="${esc(acc.id)}" ${isSelected ? 'aria-current="true"' : ''}>
        <span class="ico sm" slot="icon" aria-hidden="true">${svgIcon(isSelected ? 'check' : 'users')}</span>
        ${esc((acc.displayName || acc.username) + suffix)}
      </m3e-menu-item>`);
    }
    items.push(`<m3e-menu-item data-manage-accounts="1">
      <span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('tune')}</span>
      管理启动账号…
    </m3e-menu-item>`);
    heroMenu.innerHTML = items.join('');
  }

  function renderDialog() {
    const countEl = $('accountsCount');
    const listEl = $('accountsList');
    const defaultClientRow = $('accountsClientSessionCard');
    const refreshBtn = $('accountsRefreshAllBtn');
    const addBtn = $('accountsOpenAddBtn');
    if (!listEl) return;

    const def = getDefaultAccount();
    if (countEl) {
      countEl.textContent = isTauri
        ? `已保存 ${accounts.length} 个启动账号${def ? ` · 默认：${def.displayName || def.username}` : ' · 默认使用客户端当前登录'}`
        : '请在 Flowstrap 桌面版中添加和管理启动账号';
    }
    if (refreshBtn) refreshBtn.disabled = busy || !isTauri || !accounts.length;
    if (addBtn) addBtn.disabled = busy || !isTauri;

    if (defaultClientRow) {
      const active = !getSelectedAccount();
      defaultClientRow.classList.toggle('is-active', active);
      const actionBtn = defaultClientRow.querySelector('[data-use-client]');
      if (actionBtn) {
        actionBtn.textContent = def ? '切换为当前会话' : '默认启用中';
        actionBtn.disabled = busy || (!def && active);
      }
    }

    if (!isTauri) {
      listEl.innerHTML = `<div class="empty-block"><div class="item-title">桌面版专属功能</div><div class="item-desc">启动账号凭据使用 Windows DPAPI 加密存储，请在 Flowstrap 桌面版中使用。</div></div>`;
      return;
    }

    if (!accounts.length) {
      listEl.innerHTML = `<div class="empty-block"><div class="item-title">还没有保存的启动账号</div><div class="item-desc">点击「添加账号」，通过官方登录窗口或手动导入凭据即可在主页一键切换。</div></div>`;
      return;
    }

    listEl.innerHTML = accounts.map(acc => {
      const statusText = statusLabels[acc.status] || '未知';
      const isSelected = getSelectedAccount()?.id === acc.id;
      const tags = [acc.group, acc.note].filter(Boolean).map(t => `<span class="account-tag">${esc(t)}</span>`).join('');
      const lastUsed = formatRelativeTime(acc.lastUsedAt);
      const meta = [`@${acc.username}`, `ID ${acc.userId}`, lastUsed ? `上次使用 ${lastUsed}` : ''].filter(Boolean).join(' · ');
      return `<article class="account-card${acc.isDefault ? ' is-default' : ''}${acc.status === 'expired' ? ' is-expired' : ''}">
        <div class="account-card-main">
          ${avatarMarkup(acc, 'is-lg')}
          <div class="account-card-copy">
            <div class="account-title-row">
              <strong class="item-title">${esc(acc.displayName || acc.username)}</strong>
              <span class="account-status is-${esc(acc.status)}">${esc(statusText)}</span>
              ${acc.isDefault ? '<span class="account-tag is-default">默认启动</span>' : ''}
              ${isSelected && !acc.isDefault ? '<span class="account-tag">当前选中</span>' : ''}
              ${tags}
            </div>
            <div class="item-desc">${esc(meta)}</div>
            ${acc.status !== 'valid' && acc.statusMessage ? `<div class="account-status-msg">${esc(acc.statusMessage)}</div>` : ''}
          </div>
        </div>
        <div class="account-card-actions">
          <m3e-button variant="${acc.isDefault ? 'filled' : 'tonal'}" data-acc-default="${esc(acc.id)}" ${busy || acc.isDefault ? 'disabled' : ''}>${acc.isDefault ? '已设默认' : '设为默认'}</m3e-button>
          <m3e-icon-button variant="tonal" data-acc-refresh="${esc(acc.id)}" aria-label="刷新 ${esc(acc.displayName || acc.username)} 状态" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('refresh')}</span></m3e-icon-button>
          <m3e-icon-button variant="tonal" data-acc-edit="${esc(acc.id)}" aria-label="编辑 ${esc(acc.displayName || acc.username)} 备注" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('edit')}</span></m3e-icon-button>
          <m3e-icon-button variant="tonal" data-acc-remove="${esc(acc.id)}" aria-label="删除 ${esc(acc.displayName || acc.username)}" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('trash')}</span></m3e-icon-button>
        </div>
      </article>`;
    }).join('');
  }

  function renderAll() {
    renderHero();
    renderDialog();
  }

  function applyList(list, { preserveSelection = true } = {}) {
    accounts = Array.isArray(list) ? list : [];
    const def = getDefaultAccount();
    if (!preserveSelection || (selectedId && !accounts.some(acc => acc.id === selectedId))) {
      selectedId = def ? def.id : null;
    } else if (!selectedId && !preserveSelection) {
      selectedId = def ? def.id : null;
    }
    renderAll();
    notifyChange();
  }

  async function runBusy(fn) {
    if (busy) return;
    busy = true;
    renderDialog();
    try {
      await fn();
    } catch (error) {
      showSnackbar(message(error), 'alert');
    } finally {
      busy = false;
      renderDialog();
    }
  }

  async function load({ preserveSelection = false } = {}) {
    if (!isTauri) {
      applyList([], { preserveSelection: false });
      return;
    }
    try {
      const list = await call('accounts_list');
      applyList(list, { preserveSelection });
    } catch (error) {
      showSnackbar(message(error), 'alert');
    }
  }

  function clearAddForm() {
    const cookieInput = $('addAccountCookie');
    const noteInput = $('addAccountNote');
    const groupInput = $('addAccountGroup');
    const defaultSw = $('addAccountSetDefault');
    const hint = $('addAccountHint');
    if (cookieInput) cookieInput.value = '';
    if (noteInput) noteInput.value = '';
    if (groupInput) groupInput.value = '';
    if (defaultSw) defaultSw.checked = accounts.length === 0;
    if (hint) hint.textContent = '凭据仅用当前 Windows 账户 DPAPI 加密保存在本机，不会写入 config.json 或配置备份。';
  }

  function openAddDialog() {
    clearAddForm();
    const details = $('addAccountManual');
    if (details) details.open = false;
    if (addDialog && !addDialog.open) addDialog.showModal();
  }

  function openAccountsDialog() {
    renderDialog();
    if (accountsDialog && !accountsDialog.open) accountsDialog.showModal();
  }

  function openEditDialog(id) {
    const acc = accounts.find(item => item.id === id);
    if (!acc || !editDialog) return;
    editingId = id;
    $('editAccountTitle').textContent = `编辑 · ${acc.displayName || acc.username}`;
    $('editAccountNote').value = acc.note || '';
    $('editAccountGroup').value = acc.group || '';
    editDialog.showModal();
  }

  function bindEvents() {
    if (heroMenu) {
      heroMenu.addEventListener('click', e => {
        const manage = e.target.closest('[data-manage-accounts]');
        if (manage) {
          openAccountsDialog();
          return;
        }
        const pick = e.target.closest('[data-pick-account]');
        if (!pick) return;
        const id = pick.dataset.pickAccount || '';
        selectedId = id || null;
        renderAll();
        const chosen = getSelectedAccount();
        showSnackbar(chosen ? `本次启动将使用 ${chosen.displayName || chosen.username}` : '本次启动将使用客户端当前登录');
      });
    }

    $('accountsRefreshAllBtn')?.addEventListener('click', () => runBusy(async () => {
      const list = await call('accounts_refresh', { id: null });
      applyList(list, { preserveSelection: true });
      showSnackbar('已刷新全部启动账号状态');
    }));

    $('accountsOpenAddBtn')?.addEventListener('click', openAddDialog);

    $('accountsClientSessionCard')?.addEventListener('click', e => {
      if (!e.target.closest('[data-use-client]')) return;
      void runBusy(async () => {
        if (getDefaultAccount()) {
          const list = await call('accounts_set_default', { id: null });
          selectedId = null;
          applyList(list, { preserveSelection: true });
          showSnackbar('已切换为默认使用客户端当前登录');
        } else {
          selectedId = null;
          renderAll();
        }
      });
    });

    $('accountsList')?.addEventListener('click', e => {
      const defBtn = e.target.closest('[data-acc-default]');
      if (defBtn && !defBtn.disabled) {
        const id = defBtn.dataset.accDefault;
        void runBusy(async () => {
          const list = await call('accounts_set_default', { id });
          selectedId = id;
          applyList(list, { preserveSelection: true });
          showSnackbar('已更新默认启动账号');
        });
        return;
      }
      const refBtn = e.target.closest('[data-acc-refresh]');
      if (refBtn && !refBtn.disabled) {
        const id = refBtn.dataset.accRefresh;
        void runBusy(async () => {
          const list = await call('accounts_refresh', { id });
          applyList(list, { preserveSelection: true });
          showSnackbar('已刷新账号状态与头像');
        });
        return;
      }
      const editBtn = e.target.closest('[data-acc-edit]');
      if (editBtn && !editBtn.disabled) {
        openEditDialog(editBtn.dataset.accEdit);
        return;
      }
      const delBtn = e.target.closest('[data-acc-remove]');
      if (delBtn && !delBtn.disabled) {
        const id = delBtn.dataset.accRemove;
        const acc = accounts.find(item => item.id === id);
        void runBusy(async () => {
          const ok = await confirmAction(`确定移除启动账号「${acc?.displayName || acc?.username || ''}」？不会影响 RB-Linker 独立保存的凭据。`);
          if (!ok) return;
          const list = await call('accounts_remove', { id });
          if (selectedId === id) selectedId = null;
          applyList(list, { preserveSelection: true });
          showSnackbar('已移除启动账号');
        });
      }
    });

    $('openOfficialLoginBtn')?.addEventListener('click', () => {
      if (!isTauri) return showSnackbar('请在桌面版中使用官方登录窗口', 'alert');
      void runBusy(async () => {
        await call('accounts_open_login');
        $('addAccountHint').textContent = '已打开 Roblox 官方登录窗口，完成登录与双重验证后会自动保存并关闭窗口。';
      });
    });

    $('addAccountForm')?.addEventListener('submit', e => {
      e.preventDefault();
      if (!isTauri) return showSnackbar('请在桌面版中添加账号', 'alert');
      const cookieInput = $('addAccountCookie');
      const cookie = cookieInput.value.trim();
      const note = $('addAccountNote').value.trim();
      const group = $('addAccountGroup').value.trim();
      const setDefault = Boolean($('addAccountSetDefault').checked);
      if (!cookie) {
        $('addAccountHint').textContent = '请粘贴自己的 .ROBLOSECURITY 凭据。';
        return;
      }
      cookieInput.value = ''; // Clear immediately so credentials don't linger in DOM
      void runBusy(async () => {
        const added = await call('accounts_add_cookie', {
          cookie,
          note: note || null,
          group: group || null,
          setDefault
        });
        await load({ preserveSelection: !setDefault });
        if (setDefault && added?.id) selectedId = added.id;
        renderAll();
        addDialog?.close();
        showSnackbar(`已保存账号 ${added.displayName || added.username}`);
      });
    });

    addDialog?.addEventListener('close', clearAddForm);

    $('editAccountForm')?.addEventListener('submit', e => {
      e.preventDefault();
      if (!editingId || !isTauri) return;
      const id = editingId;
      const note = $('editAccountNote').value.trim();
      const group = $('editAccountGroup').value.trim();
      void runBusy(async () => {
        await call('accounts_update_meta', { id, note, group });
        await load({ preserveSelection: true });
        editDialog?.close();
        showSnackbar('已更新账号备注');
      });
    });
  }

  bindEvents();
  renderAll();

  return {
    load,
    getAccounts,
    getLaunchAccountId,
    openAccountsDialog,
    refreshFromBackend: () => load({ preserveSelection: true })
  };
}
