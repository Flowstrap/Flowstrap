const list = document.querySelector('#supporters');
const status = document.querySelector('#support-status');
const retry = document.querySelector('#retry-support');
const more = document.querySelector('#more-support');
const zh = document.documentElement.lang.startsWith('zh');
const shapes = ['flower','7-sided-cookie','4-leaf-clover','sunny','12-sided-cookie'];
const segmenter = new Intl.Segmenter(undefined, {granularity:'grapheme'});
let names = [];

function appendBatch() {
  const start = list.childElementCount;
  for (const [i,name] of names.slice(start,start+24).entries()) {
    const item = document.createElement('li');
    const badge = document.createElement('m3e-shape');
    badge.setAttribute('name',shapes[(start+i)%shapes.length]);
    badge.setAttribute('aria-hidden','true');
    const initial = document.createElement('span');
    initial.textContent = segmenter.segment(name)[Symbol.iterator]().next().value.segment;
    badge.append(initial);
    const label = document.createElement('bdi');
    label.textContent = name;
    item.style.setProperty('--delay',Math.min(i,8)*35+'ms');
    item.append(badge,label);
    list.append(item);
  }
  if (start) {
    const first = list.children[start];
    first.tabIndex = -1;
    first.focus();
  }
  more.hidden = list.childElementCount >= names.length;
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
    if (data.status !== 'ready' || !Array.isArray(data.names)) throw Error();
    names = data.names.filter(n=>typeof n==='string' && n.trim());
    status.textContent = names.length ? (zh?names.length+' 位支持者':String(names.length)) :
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
