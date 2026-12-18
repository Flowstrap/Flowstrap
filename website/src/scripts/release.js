const $ = selector => document.querySelector(selector);
const panel = $('#release-panel');
const messages = panel && JSON.parse($('#messages').textContent);
const version = $('.version');

function showRelease(data) {
  const {status, tag, published, bytes, sha256} = data;
  const ready = status === 'ready';
  if (tag) {
    version.textContent = tag;
    version.href = data.page;
    version.hidden = false;
  }
  if (!panel) return;
  panel.dataset.status = status;
  $('#release-title').textContent = messages[status] + (tag ? ` · ${tag}` : '');
  $('#release-description').textContent = ready ?
    `${(bytes / 1048576).toFixed(2)} MiB · ${new Date(published).toLocaleDateString(document.documentElement.lang, { dateStyle:'long' })}`
    : messages[status+'Body'] || '';
  $('#retry').hidden = status !== 'error';
  $('#build-guide').hidden = status !== 'unpublished';
  $('#asset').hidden = !ready;
  if (ready) $('#asset').href = data.url;
  $('#release-notes').hidden = !tag;
  if (tag) $('#release-notes').href = data.page;
  $('.hash').hidden = !sha256;
  $('.hash code').textContent = sha256 || '';
}

export async function checkRelease() {
  try {
    const response = await fetch('/api/release', {signal: AbortSignal.timeout(9500)});
    if (!response.ok) throw Error('Unable to look up the release');
    const data = await response.json();
    if (!['unpublished','ready','missing'].includes(data.status)) throw Error('Unexpected response');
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
      $('#release-title').tabIndex = -1;
      $('#release-title').focus({preventScroll:true});
    }
  });
  $('.hash button').addEventListener('click',async()=>{
    const label = $('.hash span');
    try {
      await navigator.clipboard.writeText($('.hash code').textContent);
      label.textContent = messages.copied;
    } catch { label.textContent = messages.manual; }
  });
}
