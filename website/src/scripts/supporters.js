const list = document.querySelector('#supporters');
const status = document.querySelector('#support-status');
const retry = document.querySelector('#retry-support');
const more = document.querySelector('#more-support');
const zh = document.documentElement.lang.startsWith('zh');
const shapes = ['flower','7-sided-cookie','4-leaf-clover','sunny','12-sided-cookie'];
const segmenter = new Intl.Segmenter(undefined, {granularity:'grapheme'});
let entries = [];

function safeAvatarPath(url) {
  if (typeof url !== 'string') return '';
  const local = url.match(/^\/supporters\/\d+\.(?:png|webp)$/);
  if (local) return local[0];
  const hosted = url.match(/^https:\/\/flowstrap\.app(\/supporters\/\d+\.(?:png|webp))$/);
  return hosted ? hosted[1] : '';
}

function normalizeEntries(data) {
  if (Array.isArray(data.supporters)) {
    return data.supporters
      .filter(item => item && typeof item.name === 'string' && item.name.trim())
      .map(item => ({
        name: item.name.trim(),
        robloxUsername: typeof item.robloxUsername === 'string' ? item.robloxUsername.trim() : '',
        avatar: safeAvatarPath(item.avatarUrl),
      }));
  }
  if (Array.isArray(data.names)) {
    return data.names
      .filter(n => typeof n === 'string' && n.trim())
      .map(name => ({ name: name.trim(), robloxUsername: '', avatar: '' }));
  }
  return null;
}

function appendBatch() {
  const start = list.childElementCount;
  for (const [i, entry] of entries.slice(start, start + 24).entries()) {
    const item = document.createElement('li');
    const badge = document.createElement('m3e-shape');
    badge.setAttribute('name', shapes[(start + i) % shapes.length]);
    badge.setAttribute('aria-hidden', 'true');
    const makeInitial = () => {
      const initial = document.createElement('span');
      initial.textContent = segmenter.segment(entry.name)[Symbol.iterator]().next().value.segment;
      return initial;
    };
    if (entry.avatar) {
      item.classList.add('has-avatar');
      const img = document.createElement('img');
      img.src = entry.avatar;
      img.alt = '';
      img.width = 64;
      img.height = 64;
      img.loading = 'lazy';
      img.addEventListener('error', () => {
        item.classList.remove('has-avatar');
        img.replaceWith(makeInitial());
      }, { once: true });
      badge.append(img);
    } else {
      badge.append(makeInitial());
    }
    const label = document.createElement('bdi');
    label.textContent = entry.name;
    item.style.setProperty('--delay', Math.min(i, 8) * 35 + 'ms');
    if (entry.robloxUsername) {
      const copy = document.createElement('div');
      copy.className = 'supporter-copy';
      const handle = document.createElement('small');
      handle.textContent = `@${entry.robloxUsername}`;
      copy.append(label, handle);
      item.append(badge, copy);
    } else {
      item.append(badge, label);
    }
    list.append(item);
  }
  if (start) {
    const first = list.children[start];
    first.tabIndex = -1;
    first.focus();
  }
  more.hidden = list.childElementCount >= entries.length;
}

async function load() {
  retry.hidden = true;
  status.textContent = zh?'正在读取名单…':'Loading…';
  try {
    const res = await fetch('/api/supporters',{signal:AbortSignal.timeout(12000)});
    if (!res.ok) throw Error();
    const data = await res.json();
    if (data.status === 'unconfigured') {
      status.textContent = zh?'名单暂未开放。':'The list is not available yet.';
      return;
    }
    const normalized = data.status === 'ready' ? normalizeEntries(data) : null;
    if (!normalized) throw Error();
    entries = normalized;
    status.textContent = entries.length ? (zh?entries.length+' 位支持者':String(entries.length)) :
      (zh?'目前还没有公开署名。':'No public names yet.');
    appendBatch();
  } catch {
    status.textContent = zh?'暂时无法读取名单。':'Unable to load the list.';
    retry.hidden = false;
  }
}
retry.addEventListener('click', load);
more.addEventListener('click', appendBatch);
load();
