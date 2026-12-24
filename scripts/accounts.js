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

export function createAccountsManager({
  call,
  isTauri,
  showSnackbar,
  confirmAction,
  escapeHTML: esc,
  svgIcon,
  onChange,
  onNavigate,
  onLaunch
}) {
  let accounts = [];
  let selectedId = null; // null = use Roblox client's current signed-in session
  let linkedAccountId = '';
  let searchQuery = '';
  let activeFilter = 'all'; // 'all' | 'valid' | 'issue' | 'group:<name>'
  let loginStatus = null; // { state: 'waiting' | 'verifying' | 'error' | 'saved', message: string }
  let busy = false;
  let editingId = null;

  const heroBtn = $('heroAccountBtn');
  const heroMenu = $('heroAccountMenu');
  const addDialog = $('addAccountDialog');
  const editDialog = $('editAccountDialog');

  const getDefaultAccount = () => accounts.find(acc => acc.isDefault) || null;
  const getSelectedAccount = () => selectedId ? accounts.find(acc => acc.id === selectedId) || null : null;
  const getLinkedAccount = () => linkedAccountId ? accounts.find(acc => acc.id === linkedAccountId) || null : null;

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

  function setLinkedAccountId(id) {
    const next = typeof id === 'string' ? id : '';
    if (next === linkedAccountId) return;
    linkedAccountId = next;
    renderPage();
  }

  function setLoginStatus(payload) {
    if (!payload || typeof payload.message !== 'string') return;
    loginStatus = { state: String(payload.state || ''), message: payload.message };
    const hint = $('addAccountHint');
    if (hint) hint.textContent = loginStatus.message;
    if (loginStatus.state === 'saved') {
      if (addDialog?.open) addDialog.close();
      loginStatus = null;
    }
    renderAccountsList();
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

  function renderBadge() {
    const badge = $('badgeAccounts');
    if (badge) badge.textContent = String(accounts.length);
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
      <span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('users')}</span>
      管理启动账号
    </m3e-menu-item>`);
    heroMenu.innerHTML = items.join('');
  }

  function renderOverview() {
    const heroCard = $('accountsDefaultHero');
    const def = getDefaultAccount();
    const sel = getSelectedAccount();
    const linked = getLinkedAccount();
    const validCount = accounts.filter(acc => acc.status === 'valid').length;
    const issueCount = accounts.filter(acc => acc.status !== 'valid').length;

    if (heroCard) {
      const showAcc = def || sel;
      const isTemp = Boolean(sel && sel.id !== def?.id);
      const isClientTemp = Boolean(!sel && def);
      heroCard.classList.toggle('is-expired', Boolean(def?.status === 'expired'));

      const overline = def ? '默认启动账号' : (sel ? '当前临时选中' : '默认启动方式');
      const title = showAcc ? (showAcc.displayName || showAcc.username) : '客户端当前登录';
      let desc = '不注入账号票据，直接沿用 Roblox Player 本机登录会话。';
      if (def) {
        const parts = [`@${def.username}`, `ID ${def.userId}`];
        if (def.note) parts.push(def.note);
        if (def.status === 'expired') parts.push('登录已失效，请重新登录');
        else if (isClientTemp) parts.push('本次启动已临时改为客户端当前登录');
        else if (isTemp) parts.push(`本次启动已临时选为 ${sel.displayName || sel.username}`);
        desc = parts.join(' · ');
      } else if (sel) {
        desc = `@${sel.username} · 本次启动生效，未设为默认`;
      }

      const mainEl = heroCard.querySelector('.accounts-default-main');
      if (mainEl) {
        mainEl.innerHTML = `
          ${avatarMarkup(showAcc, 'is-xl')}
          <div class="account-card-copy">
            <span class="accounts-overline">${esc(overline)}</span>
            <h2 class="accounts-default-name">${esc(title)}</h2>
            <div class="item-desc">${esc(desc)}</div>
          </div>
        `;
      }
    }

    const heroLaunchBtn = $('accountsHeroLaunchBtn');
    if (heroLaunchBtn) {
      const active = sel || def;
      heroLaunchBtn.innerHTML = `<span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('play')}</span>${esc(active ? `使用「${active.displayName || active.username}」启动` : '使用当前登录启动')}`;
      heroLaunchBtn.disabled = busy;
    }

    const totalEl = $('accountsStatTotal');
    if (totalEl) totalEl.textContent = String(accounts.length);

    const statusTile = $('accountsStatStatusTile');
    const statusEl = $('accountsStatStatus');
    const statusSub = $('accountsStatStatusSub');
    if (statusEl && statusSub && statusTile) {
      if (!accounts.length) {
        statusEl.textContent = '—';
        statusSub.textContent = isTauri ? '尚未保存账号' : '仅桌面版可用';
        statusTile.classList.remove('has-warning');
      } else {
        statusEl.textContent = `${validCount}/${accounts.length}`;
        statusSub.textContent = issueCount ? `${issueCount} 个需处理` : '全部账号有效';
        statusTile.classList.toggle('has-warning', issueCount > 0);
      }
    }

    const linkerEl = $('accountsStatLinker');
    const linkerExplain = $('accountsLinkerExplain');
    if (linkerEl) {
      linkerEl.textContent = linked ? (linked.displayName || linked.username) : '独立凭据';
    }
    if (linkerExplain) {
      linkerExplain.textContent = linked
        ? `当前已关联监测「${linked.displayName || linked.username} (@${linked.username})」。主页切换启动账号不会影响 RB-Linker，如需解除或更换可前往「集成」页。`
        : '默认使用独立保存的监测凭据，主页切换启动账号不会影响 RB-Linker；如需监测某个启动账号，可在「集成」页手动绑定。';
    }
  }

  function renderFilters() {
    const chipsEl = $('accountsFilterChips');
    if (!chipsEl) return;

    const groups = [...new Set(accounts.map(acc => (acc.group || '').trim()).filter(Boolean))];
    const validCount = accounts.filter(acc => acc.status === 'valid').length;
    const issueCount = accounts.filter(acc => acc.status !== 'valid').length;

    const filterDefs = [{ id: 'all', label: `全部 ${accounts.length}` }];
    if (accounts.length) filterDefs.push({ id: 'valid', label: `有效 ${validCount}` });
    if (issueCount) filterDefs.push({ id: 'issue', label: `需处理 ${issueCount}` });
    for (const g of groups) {
      filterDefs.push({ id: `group:${g}`, label: g });
    }

    if (!filterDefs.some(item => item.id === activeFilter)) activeFilter = 'all';
    chipsEl.hidden = !isTauri || accounts.length === 0;
    chipsEl.innerHTML = filterDefs.map(item =>
      `<m3e-filter-chip variant="elevated" data-filter="${esc(item.id)}" ${activeFilter === item.id ? 'selected' : ''}>${esc(item.label)}</m3e-filter-chip>`
    ).join('');
  }

  function filteredAccounts() {
    const query = searchQuery.trim().toLowerCase();
    return accounts.filter(acc => {
      if (activeFilter === 'valid' && acc.status !== 'valid') return false;
      if (activeFilter === 'issue' && acc.status === 'valid') return false;
      if (activeFilter.startsWith('group:') && (acc.group || '').trim() !== activeFilter.slice(6)) return false;
      if (!query) return true;
      const haystack = [acc.displayName, acc.username, String(acc.userId), acc.note, acc.group].join(' ').toLowerCase();
      return haystack.includes(query);
    });
  }

  function renderAccountsList() {
    const countEl = $('accountsCount');
    const listEl = $('accountsList');
    const defaultClientRow = $('accountsClientSessionCard');
    const clientBadge = $('accountsClientBadge');
    const refreshBtn = $('accountsRefreshAllBtn');
    const addBtn = $('accountsOpenAddBtn');
    if (!listEl) return;

    const def = getDefaultAccount();
    const sel = getSelectedAccount();
    const visible = filteredAccounts();
    const isFiltering = Boolean(searchQuery.trim() || activeFilter !== 'all');

    if (countEl) {
      if (!isTauri) countEl.textContent = '请在 Flowstrap 桌面版中添加和管理启动账号';
      else if (loginStatus && (loginStatus.state === 'verifying' || loginStatus.state === 'error')) countEl.textContent = loginStatus.message;
      else if (isFiltering) countEl.textContent = `显示 ${visible.length} / ${accounts.length} 个账号`;
      else countEl.textContent = `共 ${accounts.length} 个账号`;
      countEl.classList.toggle('is-error', loginStatus?.state === 'error');
    }
    if (refreshBtn) refreshBtn.disabled = busy || !isTauri || !accounts.length;
    if (addBtn) addBtn.disabled = busy || !isTauri;

    if (defaultClientRow) {
      const isClientActive = !sel;
      defaultClientRow.classList.toggle('is-active', !def && isClientActive);
      if (clientBadge) {
        if (!def) {
          clientBadge.hidden = false;
          clientBadge.textContent = '默认启用';
          clientBadge.classList.add('is-default');
        } else if (isClientActive) {
          clientBadge.hidden = false;
          clientBadge.textContent = '当前选中';
          clientBadge.classList.remove('is-default');
        } else {
          clientBadge.hidden = true;
        }
      }
      const actionBtn = defaultClientRow.querySelector('[data-use-client]');
      if (actionBtn) {
        actionBtn.textContent = def ? '切换回默认会话' : '默认启用中';
        actionBtn.disabled = busy || (!def && isClientActive);
      }
    }

    if (!isTauri) {
      listEl.innerHTML = `<div class="empty-block"><div class="item-title">桌面版专属功能</div><div class="item-desc">启动账号凭据使用 Windows DPAPI 加密存储，请在 Flowstrap 桌面版中使用。</div></div>`;
      return;
    }

    if (!accounts.length) {
      listEl.innerHTML = `<div class="empty-block">
        <div class="item-title">还没有保存的启动账号</div>
        <div class="item-desc">推荐打开 Roblox 官方登录窗口完成登录，也可手动导入凭据，之后即可在主页一键切换。</div>
        <div class="heading-actions">
          <m3e-button variant="filled" id="accountsEmptyOfficialBtn"><span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('globe')}</span>打开官方登录窗口</m3e-button>
          <m3e-button variant="tonal" id="accountsEmptyManualBtn"><span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('plus')}</span>手动粘贴凭据</m3e-button>
        </div>
      </div>`;
      return;
    }

    if (!visible.length) {
      listEl.innerHTML = `<div class="empty-block">
        <div class="item-title">没有匹配的启动账号</div>
        <div class="item-desc">换个关键词或清空当前筛选条件。</div>
        <m3e-button variant="tonal" id="accountsClearFiltersBtn">清空筛选</m3e-button>
      </div>`;
      return;
    }

    listEl.innerHTML = visible.map(acc => {
      const statusText = statusLabels[acc.status] || '未知';
      const isSelected = sel?.id === acc.id;
      const isLinked = Boolean(linkedAccountId && acc.id === linkedAccountId);
      const tags = [acc.group, acc.note].filter(Boolean).map(t => `<span class="account-tag">${esc(t)}</span>`).join('');
      const verified = formatRelativeTime(acc.lastVerifiedAt);
      const lastUsed = formatRelativeTime(acc.lastUsedAt);
      const timeline = [
        verified ? `上次验证 ${verified}` : '',
        lastUsed ? `上次使用 ${lastUsed}` : '尚未使用'
      ].filter(Boolean).join(' · ');

      return `<article class="account-card${acc.isDefault ? ' is-default' : ''}${acc.status === 'expired' ? ' is-expired' : ''}">
        <div class="account-card-main">
          ${avatarMarkup(acc, 'is-lg')}
          <div class="account-card-copy">
            <div class="account-title-row">
              <strong class="item-title">${esc(acc.displayName || acc.username)}</strong>
              <span class="account-status is-${esc(acc.status)}">${esc(statusText)}</span>
              ${acc.isDefault ? '<span class="account-tag is-default">默认启动</span>' : ''}
              ${isSelected && !acc.isDefault ? '<span class="account-tag">当前选中</span>' : ''}
              ${isLinked ? '<span class="account-tag is-linker">RB-Linker 监测中</span>' : ''}
              ${tags}
            </div>
            <div class="item-desc">${esc(`@${acc.username} · ID ${acc.userId}`)}</div>
            <div class="account-meta-line">${esc(timeline)}</div>
            ${acc.status !== 'valid' && acc.statusMessage ? `<div class="account-status-msg">${esc(acc.statusMessage)}</div>` : ''}
          </div>
        </div>
        <div class="account-card-actions">
          <m3e-button variant="tonal" data-acc-launch="${esc(acc.id)}" ${busy ? 'disabled' : ''}>
            <span class="ico sm" slot="icon" aria-hidden="true">${svgIcon('play')}</span>启动
          </m3e-button>
          <m3e-button variant="${acc.isDefault ? 'filled' : 'tonal'}" data-acc-default="${esc(acc.id)}" ${busy || acc.isDefault ? 'disabled' : ''}>
            ${acc.isDefault ? '已设默认' : '设为默认'}
          </m3e-button>
          <div class="account-icon-actions">
            <m3e-icon-button variant="tonal" data-acc-refresh="${esc(acc.id)}" aria-label="刷新 ${esc(acc.displayName || acc.username)} 状态" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('refresh')}</span></m3e-icon-button>
            <m3e-icon-button variant="tonal" data-acc-edit="${esc(acc.id)}" aria-label="编辑 ${esc(acc.displayName || acc.username)} 备注" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('edit')}</span></m3e-icon-button>
            <m3e-icon-button variant="tonal" data-acc-remove="${esc(acc.id)}" aria-label="删除 ${esc(acc.displayName || acc.username)}" ${busy ? 'disabled' : ''}><span class="ico sm" aria-hidden="true">${svgIcon('trash')}</span></m3e-icon-button>
          </div>
        </div>
      </article>`;
    }).join('');
  }

  function renderPage() {
    renderBadge();
    renderOverview();
    renderFilters();
    renderAccountsList();
  }

  function renderAll() {
    renderHero();
    renderPage();
  }

  function applyList(list, { preserveSelection = true } = {}) {
    accounts = Array.isArray(list) ? list : [];
    const def = getDefaultAccount();
    if (!preserveSelection || (selectedId && !accounts.some(acc => acc.id === selectedId))) {
      selectedId = def ? def.id : null;
    }
    renderAll();
    notifyChange();
  }

  async function runBusy(fn) {
    if (busy) return;
    busy = true;
    renderPage();
    try {
      await fn();
    } catch (error) {
      showSnackbar(message(error), 'alert');
    } finally {
      busy = false;
      renderPage();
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

  function openAddDialog({ manual = false } = {}) {
    clearAddForm();
    const details = $('addAccountManual');
    if (details) details.open = manual;
    if (addDialog && !addDialog.open) addDialog.showModal();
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

  function triggerOfficialLogin() {
    if (!isTauri) return showSnackbar('请在桌面版中使用官方登录窗口', 'alert');
    void runBusy(async () => {
      await call('accounts_open_login');
      const hint = $('addAccountHint');
      if (hint) hint.textContent = '已打开 Roblox 官方登录窗口，完成登录与双重验证后会自动保存并关闭窗口。';
      showSnackbar('已打开 Roblox 官方登录窗口');
    });
  }

  function bindEvents() {
    heroMenu?.addEventListener('click', e => {
      const manage = e.target.closest('[data-manage-accounts]');
      if (manage) {
        onNavigate?.('accounts');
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

    $('accountsHeroLaunchBtn')?.addEventListener('click', () => {
      if (typeof onLaunch === 'function') onLaunch();
    });
    $('accountsOpenAddBtn')?.addEventListener('click', () => openAddDialog());
    $('accountsJumpLinker')?.addEventListener('click', () => onNavigate?.('integrations'));
    $('accountsOpenIntegrationsBtn')?.addEventListener('click', () => onNavigate?.('integrations'));

    $('accountsRefreshAllBtn')?.addEventListener('click', () => runBusy(async () => {
      const list = await call('accounts_refresh', { id: null });
      applyList(list, { preserveSelection: true });
      showSnackbar('已刷新全部启动账号状态');
    }));

    $('accountsSearch')?.addEventListener('input', e => {
      searchQuery = e.target.value || '';
      renderAccountsList();
    });
    $('accountsSearchBar')?.addEventListener('clear', () => {
      searchQuery = '';
      const input = $('accountsSearch');
      if (input) {
        input.value = '';
        input.dispatchEvent(new Event('input', { bubbles: true }));
      }
      renderAccountsList();
    });

    $('accountsFilterChips')?.addEventListener('click', e => {
      const chip = e.target.closest('m3e-filter-chip[data-filter]');
      if (!chip) return;
      e.preventDefault();
      activeFilter = chip.dataset.filter || 'all';
      renderFilters();
      renderAccountsList();
    });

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
      if (e.target.closest('#accountsEmptyOfficialBtn')) {
        triggerOfficialLogin();
        return;
      }
      if (e.target.closest('#accountsEmptyManualBtn')) {
        openAddDialog({ manual: true });
        return;
      }
      if (e.target.closest('#accountsClearFiltersBtn')) {
        searchQuery = '';
        activeFilter = 'all';
        const input = $('accountsSearch');
        if (input) {
          input.value = '';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        }
        renderFilters();
        renderAccountsList();
        return;
      }
      const launchBtn = e.target.closest('[data-acc-launch]');
      if (launchBtn && !launchBtn.disabled) {
        selectedId = launchBtn.dataset.accLaunch;
        renderAll();
        if (typeof onLaunch === 'function') onLaunch();
        return;
      }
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
        const linkedWarn = id === linkedAccountId ? '该账号正被 RB-Linker 关联监测，移除后将断开关联。' : '不会影响 RB-Linker 独立保存的凭据。';
        void runBusy(async () => {
          const ok = await confirmAction(`确定移除启动账号「${acc?.displayName || acc?.username || ''}」？${linkedWarn}`);
          if (!ok) return;
          const list = await call('accounts_remove', { id });
          if (selectedId === id) selectedId = null;
          if (linkedAccountId === id) linkedAccountId = '';
          applyList(list, { preserveSelection: true });
          showSnackbar('已移除启动账号');
        });
      }
    });

    $('openOfficialLoginBtn')?.addEventListener('click', triggerOfficialLogin);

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
    enter: () => renderPage(),
    getAccounts,
    getLaunchAccountId,
    setLinkedAccountId,
    setLoginStatus,
    openAddDialog,
    refreshFromBackend: () => load({ preserveSelection: true })
  };
}
