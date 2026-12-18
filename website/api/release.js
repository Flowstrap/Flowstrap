const repository = 'Flowstrap/Flowstrap';
const source = `https://api.github.com/repos/${repository}/releases/latest`;
const github = `https://github.com/${repository}/releases`;

// The repository controls the release, but arbitrary URLs in its metadata must
// never become a download link. Accept only uploaded x64 NSIS assets on this tag.
export function selectRelease(release) {
  if (release?.draft || release?.prerelease) return { status: 'unpublished' };
  const { tag_name: tag, published_at: published, assets } = release;
  if (typeof tag !== 'string' || !/^\w[\w.+-]{0,79}$/.test(tag) ||
      !Array.isArray(assets) || !Number.isFinite(Date.parse(published))) {
    throw new Error('Invalid GitHub release');
  }
  const info = { tag, published, page: `${github}/tag/${tag}` };
  const asset = assets.find(a => a?.state === 'uploaded' && a.size > 0 && Number.isSafeInteger(a.size) &&
    /^Flowstrap_[0-9][\w.+-]*_x64-setup\.exe$/i.test(a.name) &&
    a.browser_download_url === `${github}/download/${tag}/${a.name}`);
  if (!asset) return { status: 'missing', ...info };
  return {
    status: 'ready', ...info, name: asset.name, bytes: asset.size, url: asset.browser_download_url,
    sha256: /^sha256:[a-f0-9]{64}$/i.test(asset.digest) ? asset.digest.slice(7) : null,
  };
}

export default async function release(req, res) {
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.setHeader('Allow', 'GET, HEAD');
    res.statusCode = 405;
    return res.end(JSON.stringify({ status: 'method-not-allowed' }));
  }
  let data;
  try {
    const result = await fetch(source, {
      headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'Flowstrap-website' },
      signal: AbortSignal.timeout(6500), redirect: 'error',
    });
    if (result.status === 404) data = { status: 'unpublished' };
    else if (result.ok) data = selectRelease(await result.json());
    else throw new Error('GitHub unavailable');
    res.setHeader('Cache-Control', 'public, max-age=0, must-revalidate');
    res.setHeader('Vercel-CDN-Cache-Control', 'public, s-maxage=300');
  } catch {
    res.statusCode = 502;
    data = { status: 'error' };
  }
  res.end(req.method === 'HEAD' ? undefined : JSON.stringify(data));
}
