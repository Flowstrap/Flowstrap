const $ = selector => document.querySelector(selector);
const panel = $('#release-panel');
const messages = panel && JSON.parse($('#messages').textContent);
const version = $('.version');

function fillBlock(block, data, preview = false) {
  const {status, tag, published, bytes, sha256} = data;
  const ready = status === 'ready';
  block.querySelector('h2').textContent = messages[preview ? 'preview' : status] + (tag ? ` · ${tag}` : '');
  block.querySelector('.release-description').textContent = ready ?
    `${(bytes / 1048576).toFixed(2)} MiB · ${new Date(published).toLocaleDateString(document.documentElement.lang, { dateStyle:'long' })}`
    : messages[status+'Body'] || '';
  const asset = block.querySelector(preview ? '#preview-asset' : '#asset');
  asset.hidden = !ready;
  if (ready) asset.href = data.url;
  const notes = block.querySelector('.release-notes');
  notes.hidden = !tag;
  if (tag) notes.href = data.page;
  block.querySelector('.hash').hidden = !sha256;
  block.querySelector('.hash code').textContent = sha256 || '';
}

function showRelease(data) {
  const hasPreview = data.preview?.status === 'ready';
  const previewOnly = hasPreview && data.status !== 'ready';
  const featured = previewOnly ? data.preview : data;
  version.hidden = !featured.tag;
  if (featured.tag) {
    version.textContent = featured.tag;
    version.href = featured.page;
  }
  if (!panel) return;
  panel.dataset.status = previewOnly ? 'preview' : data.status;
  $('#stable-release').hidden = previewOnly;
  $('#preview-release').hidden = !hasPreview;
  $('#retry').hidden = data.status !== 'error';
  $('#build-guide').hidden = data.status !== 'unpublished';
  if (!previewOnly) fillBlock($('#stable-release'), data);
  if (hasPreview) fillBlock($('#preview-release'), data.preview, true);
}

export async function checkRelease() {
  try {
    const response = await fetch('/api/release', {signal: AbortSignal.timeout(9500)});
    if (!response.ok) throw Error('Unable to look up the release');
    const data = await response.json();
    if (!['unpublished','ready','missing'].includes(data.status) && data.preview?.status !== 'ready') throw Error('Unexpected response');
    showRelease(data);
  } catch {
    showRelease({status:'error'});
  }
}

if (panel) {
  $('#retry').addEventListener('click',async()=>{
    showRelease({status:'loading'});
    await checkRelease();
    if (document.activeElement === document.body) {
      const title = panel.querySelector('.release-block:not([hidden]) h2');
      title.tabIndex = -1;
      title.focus({preventScroll:true});
    }
  });
  for (const hash of panel.querySelectorAll('.hash')) {
    hash.querySelector('button').addEventListener('click', async () => {
      const label = hash.querySelector('span');
      try {
        await navigator.clipboard.writeText(hash.querySelector('code').textContent);
        label.textContent = messages.copied;
      } catch { label.textContent = messages.manual; }
    });
  }
}
