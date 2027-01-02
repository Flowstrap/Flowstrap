const $ = selector => document.querySelector(selector);
const panel = $('#mobile-release-panel');
const messages = panel && JSON.parse($('#mobile-messages').textContent);

const hasValidHash = sha => /^[a-f0-9]{64}$/i.test(sha);
const flowstrapCdnUrl = target => `https://dl.flowstrap.app/api/proxy?url=${encodeURIComponent(target)}`;
const dailyArtifactId = url => /^https:\/\/nightly\.link\/Flowstrap\/Flowstrap-Mobile\/actions\/artifacts\/([1-9]\d*)\.zip$/i.exec(url || '')?.[1] || null;
const cdnUrlFor = data => {
  if (!hasValidHash(data.sha256)) return null;
  if (data.archive) {
    const id = dailyArtifactId(data.url);
    return id ? flowstrapCdnUrl(data.url) : null;
  }
  if (!/^v?\d[\w.+-]{0,79}$/i.test(data.tag)) return null;
  const ok = new RegExp(`^https://github\\.com/Flowstrap/Flowstrap-Mobile/releases/download/${data.tag.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}/flowstrap-[\\w.+-]+\\.apk$`, 'i').test(data.url);
  return ok ? flowstrapCdnUrl(data.url) : null;
};

function fillBlock(block, data, kind) {
  const { status, tag, published, bytes, sha256 } = data;
  const ready = status === 'ready';
  const headingKey = kind === 'preview' ? 'preview' : kind === 'daily' ? 'daily' : status;
  block.querySelector('h2').textContent = messages[headingKey] + (tag ? ` ${tag}` : '');
  block.querySelector('.release-description').textContent = ready
    ? `${(bytes / 1048576).toFixed(2)} MiB  ${new Date(published).toLocaleDateString(document.documentElement.lang, { dateStyle: 'long' })}`
    : messages[`${status}Body`] || '';

  const cdnUrl = ready ? cdnUrlFor(data) : null;
  const assetSelector = kind === 'preview' ? '#mobile-preview-asset' : kind === 'daily' ? '#mobile-daily-asset' : '#mobile-asset';
  const asset = block.querySelector(assetSelector);
  if (asset) {
    asset.hidden = !ready;
    if (ready) asset.href = cdnUrl || data.url;
    else asset.removeAttribute('href');
  }

  const proxy = block.querySelector('.proxy-asset');
  const proxyNote = block.querySelector('.proxy-note');
  if (proxy && proxyNote) {
    proxy.hidden = proxyNote.hidden = !cdnUrl;
    if (cdnUrl) proxy.href = data.url;
    else proxy.removeAttribute('href');
  }

  const notes = block.querySelector('.release-notes');
  if (notes) {
    notes.hidden = !data.page;
    if (data.page) notes.href = data.page;
  }

  const hashBox = block.querySelector('.hash');
  if (hashBox) {
    hashBox.hidden = !sha256;
    hashBox.querySelector('code').textContent = sha256 || '';
  }
}

function showMobileRelease(data) {
  const hasStable = data.status === 'ready';
  const hasPreview = data.preview?.status === 'ready';
  const hasDaily = data.daily?.status === 'ready';

  const panelStatus = hasStable ? 'ready' : hasPreview ? 'preview' : hasDaily ? 'daily' : data.status;
  panel.dataset.status = panelStatus;
  const showStableBlock = hasStable || (!hasPreview && !hasDaily);
  $('#mobile-stable-release').hidden = !showStableBlock;
  $('#mobile-preview-release').hidden = !hasPreview;
  $('#mobile-daily-release').hidden = !hasDaily;

  $('#mobile-retry').hidden = !(data.status === 'error' && !hasPreview && !hasDaily);
  $('#mobile-build-guide').hidden = !(data.status === 'unpublished' && !hasPreview && !hasDaily);

  if (showStableBlock) fillBlock($('#mobile-stable-release'), data, 'stable');
  if (hasPreview) fillBlock($('#mobile-preview-release'), data.preview, 'preview');
  if (hasDaily) fillBlock($('#mobile-daily-release'), data.daily, 'daily');
}

export async function checkMobileRelease() {
  try {
    const response = await fetch('/api/mobile-release', { signal: AbortSignal.timeout(9500) });
    if (!response.ok) throw Error('Unable to look up mobile releases');
    const data = await response.json();
    const valid = ['unpublished', 'ready', 'missing'].includes(data.status) ||
      data.preview?.status === 'ready' || data.daily?.status === 'ready';
    if (!valid) throw Error('Unexpected response');
    showMobileRelease(data);
  } catch {
    showMobileRelease({ status: 'error' });
  }
}

if (panel) {
  $('#mobile-retry').addEventListener('click', async () => {
    showMobileRelease({ status: 'loading' });
    await checkMobileRelease();
    if (document.activeElement === document.body) {
      const title = panel.querySelector('.release-block:not([hidden]) h2');
      if (title) {
        title.tabIndex = -1;
        title.focus({ preventScroll: true });
      }
    }
  });
  for (const hash of panel.querySelectorAll('.hash')) {
    hash.querySelector('button').addEventListener('click', async () => {
      const label = hash.querySelector('span');
      try {
        await navigator.clipboard.writeText(hash.querySelector('code').textContent);
        label.textContent = messages.copied;
      } catch {
        label.textContent = messages.manual;
      }
    });
  }
}
