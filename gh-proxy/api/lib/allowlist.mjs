const ALLOWED_INITIAL_RULES = {
  'github.com': [
    /^\/Flowstrap\/Flowstrap\/releases\/download\/[^?#]+$/,
    /^\/Flowstrap\/Flowstrap\/releases\.atom$/,
    /^\/Flowstrap\/Flowstrap\/actions\/(?:workflows\/ci\.yml|runs\/\d+)$/,
    /^\/Flowstrap\/Flowstrap-Mobile\/releases\/download\/[^?#]+$/,
    /^\/Flowstrap\/Flowstrap-Mobile\/releases\.atom$/,
    /^\/Flowstrap\/Flowstrap\/archive\/[^?#]+$/,
    /^\/Flowstrap\/Flowstrap-Mobile\/archive\/[^?#]+$/,
    /^\/Yatmt\/CRD-APK\/releases\/download\/[^?#]+$/
  ],
  'raw.githubusercontent.com': [
    /^\/Flowstrap\/Flowstrap\/[^?#]+$/,
    /^\/Flowstrap\/Flowstrap-Mobile\/[^?#]+$/,
    /^\/klikos-modloader\/marketplace\/[^?#]+$/,
    /^\/google\/fonts\/[0-9a-f]{40}\/ofl\/[^?#]+\.(?:ttf|otf)$/
  ],
  'api.github.com': [
    /^\/repos\/Flowstrap\/Flowstrap\/releases(?:\/[^?#]*)?$/,
    /^\/repos\/Flowstrap\/Flowstrap\/actions\/(?:runs|artifacts|workflows\/[A-Za-z0-9._-]+\.yml\/runs)(?:\/[^?#]*)?$/,
    /^\/repos\/Flowstrap\/Flowstrap-Mobile\/releases(?:\/[^?#]*)?$/,
    /^\/repos\/Flowstrap\/Flowstrap-Mobile\/actions\/(?:runs|artifacts|workflows\/[A-Za-z0-9._-]+\.yml\/runs)(?:\/[^?#]*)?$/,
    /^\/repos\/Yatmt\/CRD-APK\/releases(?:\/[^?#]*)?$/,
    /^\/repos\/klikos-modloader\/marketplace\/(?:git\/trees|contents)\/[^?#]+$/,
    /^\/repositories\/(?:520583586|1320240172)\/git\/(?:trees\/HEAD|blobs\/[0-9a-f]{40})$/
  ],
  'nightly.link': [
    /^\/Flowstrap\/Flowstrap\/actions\/artifacts\/[1-9]\d*\.zip$/,
    /^\/Flowstrap\/Flowstrap-Mobile\/actions\/artifacts\/[1-9]\d*\.zip$/
  ],
  'clientsettingscdn.roblox.com': [
    /^\/v2\/client-version\/(?:WindowsPlayer|WindowsStudio64)(?:\/channel\/[A-Za-z0-9._-]+)?$/
  ],
  'clientsettings.roblox.com': [
    /^\/v2\/client-version\/(?:WindowsPlayer|WindowsStudio64)(?:\/channel\/[A-Za-z0-9._-]+)?$/
  ],
  'setup.rbxcdn.com': [
    /^\/DeployHistory\.txt$/
  ],
  'setup-rbxcdn.github.io': [
    /^\/DeployHistory\.txt$/
  ]
};

const FLOWSTRAP_ARTIFACT_API =
  /^\/repos\/Flowstrap\/(Flowstrap|Flowstrap-Mobile)\/actions\/artifacts\/([1-9]\d*)\/zip$/;

const ALLOWED_REDIRECT_HOSTS = [
  /^github\.com$/,
  /^api\.github\.com$/,
  /^raw\.githubusercontent\.com$/,
  /^objects\.githubusercontent\.com$/,
  /^release-assets\.githubusercontent\.com$/,
  /^codeload\.github\.com$/,
  /^[a-z0-9-]+\.actions\.githubusercontent\.com$/,
  /^productionresultssa\d+\.blob\.core\.windows\.net$/
];

/**
 * Normalizes target URLs from path-style (`https:/github.com/...` after CDN slash collapsing)
 * or query-style (`?url=https://github.com/...`) into a canonical HTTPS URL string.
 */
export function normalizeTargetUrl(raw) {
  if (typeof raw !== 'string') return null;
  let cleaned = raw.trim().replace(/^\/+/, '');
  if (!cleaned) return null;
  // Many CDNs and proxies collapse `https://` in URL paths into `https:/`.
  if (/^https:\/(?!\/)/i.test(cleaned)) {
    cleaned = cleaned.replace(/^https:\//i, 'https://');
  }
  if (!/^https:\/\//i.test(cleaned)) return null;
  return cleaned;
}

function parseSafeHttpsUrl(rawUrl) {
  let url;
  try {
    url = new URL(rawUrl);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:') return null;
  if (url.username || url.password) return null;
  if (url.port && url.port !== '443') return null;
  if (url.pathname.includes('..') || url.pathname.includes('\\')) return null;
  return url;
}

export function validateInitialTargetUrl(rawUrl) {
  const normalized = normalizeTargetUrl(rawUrl);
  if (!normalized) return { ok: false, error: 'Invalid or non-HTTPS target URL' };
  const url = parseSafeHttpsUrl(normalized);
  if (!url) return { ok: false, error: 'Malformed target URL' };

  const host = url.hostname.toLowerCase();
  const patterns = ALLOWED_INITIAL_RULES[host];
  if (!patterns || !patterns.some((re) => re.test(url.pathname))) {
    return { ok: false, error: `Target not allowed: ${host}${url.pathname}` };
  }
  return { ok: true, url };
}

export function validateRedirectHopUrl(rawUrl) {
  const url = parseSafeHttpsUrl(rawUrl);
  if (!url) return { ok: false, error: 'Malformed redirect hop URL' };
  const host = url.hostname.toLowerCase();
  if (!ALLOWED_REDIRECT_HOSTS.some((re) => re.test(host))) {
    return { ok: false, error: `Redirect host not allowed: ${host}` };
  }
  return { ok: true, url };
}

export function resolveActionsArtifactFallback(initialUrl) {
  if (initialUrl.hostname.toLowerCase() !== 'api.github.com') return null;
  const match = FLOWSTRAP_ARTIFACT_API.exec(initialUrl.pathname);
  if (!match) return null;
  const [, repo, artifactId] = match;
  return new URL(`https://nightly.link/Flowstrap/${repo}/actions/artifacts/${artifactId}.zip`);
}

export function computeCacheControl(initialUrl) {
  const host = initialUrl.hostname.toLowerCase();
  const path = initialUrl.pathname;

  if (host === 'github.com') {
    if (path.includes('/releases/download/')) {
      return 'public, max-age=86400, s-maxage=604800, immutable';
    }
    return 'public, max-age=30, s-maxage=60, stale-while-revalidate=120';
  }
  if (host === 'raw.githubusercontent.com' && /\/[0-9a-f]{40}\//i.test(path)) {
    return 'public, max-age=86400, s-maxage=604800, immutable';
  }
  if (host === 'nightly.link') {
    return 'public, max-age=3600, s-maxage=86400, immutable';
  }
  if (host === 'api.github.com') {
    if (/\/git\/blobs\/[0-9a-f]{40}$/i.test(path)) {
      return 'public, max-age=86400, s-maxage=604800, immutable';
    }
    if (path.endsWith('/zip')) {
      return 'public, max-age=3600, s-maxage=86400, immutable';
    }
    return 'public, max-age=30, s-maxage=60, stale-while-revalidate=120';
  }
  if (host === 'clientsettingscdn.roblox.com' || host === 'clientsettings.roblox.com') {
    return 'public, max-age=15, s-maxage=30, stale-while-revalidate=60';
  }
  if ((host === 'setup.rbxcdn.com' || host === 'setup-rbxcdn.github.io') && path === '/DeployHistory.txt') {
    return 'public, max-age=60, s-maxage=300, stale-while-revalidate=600';
  }
  return 'public, max-age=300, s-maxage=1800';
}
