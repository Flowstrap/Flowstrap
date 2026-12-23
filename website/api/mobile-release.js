const repository = 'Flowstrap/Flowstrap-Mobile';
const source = `https://api.github.com/repos/${repository}`;
const github = `https://github.com/${repository}`;

const hasValidHash = digest => /^sha256:[a-f0-9]{64}$/i.test(digest);

// Only uploaded, signed release APKs on the exact tag download path are accepted.
export function selectMobileRelease(release, preview = false) {
  if (release?.draft || Boolean(release?.prerelease) !== preview) return { status: 'unpublished' };
  const { tag_name: tag, published_at: published, assets } = release;
  if (typeof tag !== 'string' || !/^\w[\w.+-]{0,79}$/.test(tag) ||
      !Array.isArray(assets) || !Number.isFinite(Date.parse(published))) {
    throw new Error('Invalid GitHub release');
  }
  const info = { tag, published, page: `${github}/releases/tag/${tag}` };
  const candidates = assets.filter(a => a?.state === 'uploaded' && a.size > 0 && Number.isSafeInteger(a.size) &&
    /^flowstrap-[\w.+-]+\.apk$/i.test(a.name) &&
    !/(unsigned|debug)/i.test(a.name) &&
    a.browser_download_url === `${github}/releases/download/${tag}/${a.name}`);
  const asset = candidates.find(a => /universal/i.test(a.name)) || candidates[0];
  if (!asset) return { status: 'missing', ...info };
  return {
    status: 'ready', ...info, name: asset.name, bytes: asset.size, url: asset.browser_download_url,
    sha256: hasValidHash(asset.digest) ? asset.digest.slice(7) : null,
  };
}

function selectMobilePreview(releases) {
  if (!Array.isArray(releases)) throw new Error('Invalid GitHub releases');
  const candidates = releases.filter(r => r?.prerelease === true && !r.draft)
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at));
  for (const item of candidates) {
    const preview = selectMobileRelease(item, true);
    if (preview.status === 'ready') return preview;
  }
  return null;
}

export function selectMobileDaily(payload) {
  if (!Array.isArray(payload?.artifacts)) throw new Error('Invalid GitHub artifacts');
  const candidates = payload.artifacts.filter(item =>
    item?.expired === false &&
    Number.isSafeInteger(item.id) && item.id > 0 &&
    Number.isSafeInteger(item.size_in_bytes) && item.size_in_bytes > 0 &&
    Number.isFinite(Date.parse(item.created_at)) &&
    item.workflow_run?.head_branch === 'main' &&
    Number.isSafeInteger(item.workflow_run?.id) && item.workflow_run.id > 0 &&
    typeof item.name === 'string' &&
    /^flowstrap-android-v[0-9][\w.+-]{0,79}$/i.test(item.name)
  ).sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at));
  const item = candidates[0];
  if (!item) return null;
  return {
    status: 'ready',
    tag: item.name.replace(/^flowstrap-android-/i, ''),
    name: `${item.name}.zip`,
    published: item.created_at,
    bytes: item.size_in_bytes,
    url: `https://nightly.link/${repository}/actions/artifacts/${item.id}.zip`,
    page: `${github}/actions/runs/${item.workflow_run.id}`,
    sha256: hasValidHash(item.digest) ? item.digest.slice(7) : null,
    archive: true,
  };
}

async function fetchJson(path, allow404 = false) {
  const result = await fetch(`${source}${path}`, {
    headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'Flowstrap-website' },
    signal: AbortSignal.timeout(6500), redirect: 'error',
  });
  if (allow404 && result.status === 404) return null;
  if (!result.ok) throw new Error('GitHub unavailable');
  return result.json();
}

async function readChannel(kind) {
  if (kind === 'stable') {
    const json = await fetchJson('/releases/latest', true);
    return json ? selectMobileRelease(json) : { status: 'unpublished' };
  }
  if (kind === 'preview') {
    return selectMobilePreview(await fetchJson('/releases?per_page=20'));
  }
  return selectMobileDaily(await fetchJson('/actions/artifacts?per_page=20'));
}

export default async function mobileRelease(req, res) {
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.setHeader('Allow', 'GET, HEAD');
    res.statusCode = 405;
    return res.end(JSON.stringify({ status: 'method-not-allowed' }));
  }
  const [stable, preview, daily] = await Promise.allSettled([
    readChannel('stable'), readChannel('preview'), readChannel('daily'),
  ]);
  let data = stable.value ?? { status: 'error' };
  if (preview.value) data.preview = preview.value;
  if (daily.value) data.daily = daily.value;
  const allOk = stable.status === 'fulfilled' && preview.status === 'fulfilled' && daily.status === 'fulfilled';
  if (allOk) {
    res.setHeader('Cache-Control', 'public, max-age=0, must-revalidate');
    res.setHeader('Vercel-CDN-Cache-Control', 'public, s-maxage=300');
  } else if (data.status !== 'ready' && data.preview?.status !== 'ready' && data.daily?.status !== 'ready') {
    res.statusCode = 502;
    data = { status: 'error' };
  }
  res.end(req.method === 'HEAD' ? undefined : JSON.stringify(data));
}
