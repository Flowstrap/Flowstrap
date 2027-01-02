import {
  computeCacheControl,
  validateInitialTargetUrl,
  validateRedirectHopUrl
} from './lib/allowlist.mjs';

const MAX_REDIRECTS = 5;
const UPSTREAM_USER_AGENT = 'Flowstrap-Accelerator/1.0';
const PASSTHROUGH_RESPONSE_HEADERS = [
  'content-type',
  'content-length',
  'content-range',
  'accept-ranges',
  'content-disposition',
  'etag',
  'last-modified'
];

function extractRawTarget(requestUrl) {
  const req = new URL(requestUrl);
  if (req.searchParams.get('health') === '1' || req.pathname === '/' || req.pathname === '/health') {
    return { health: true };
  }

  const directUrl = req.searchParams.get('url');
  if (directUrl) {
    return { health: false, rawTarget: directUrl };
  }

  const rewrittenTarget = req.searchParams.get('target');
  if (rewrittenTarget) {
    const extraParams = new URLSearchParams(req.searchParams);
    extraParams.delete('target');
    const qs = extraParams.toString();
    const rawTarget = qs ? `${rewrittenTarget}?${qs}` : rewrittenTarget;
    return { health: false, rawTarget };
  }

  // Fallback for direct invocation without rewrite
  const stripped = req.pathname.replace(/^\/api\/proxy\/?/, '');
  if (!stripped) return { health: true };
  return { health: false, rawTarget: `${stripped}${req.search}` };
}

function buildUpstreamHeaders(request, targetHost) {
  const headers = new Headers();
  headers.set('User-Agent', UPSTREAM_USER_AGENT);
  const range = request.headers.get('range');
  if (range) headers.set('Range', range);
  const ifNoneMatch = request.headers.get('if-none-match');
  if (ifNoneMatch) headers.set('If-None-Match', ifNoneMatch);
  const ifModifiedSince = request.headers.get('if-modified-since');
  if (ifModifiedSince) headers.set('If-Modified-Since', ifModifiedSince);
  const accept = request.headers.get('accept');
  if (accept) {
    headers.set('Accept', accept);
  } else if (targetHost === 'api.github.com') {
    headers.set('Accept', 'application/vnd.github+json');
  }
  if (targetHost === 'api.github.com' && process.env.GITHUB_TOKEN) {
    headers.set('Authorization', `Bearer ${process.env.GITHUB_TOKEN}`);
  }
  return headers;
}

async function fetchFollowingVerifiedRedirects(initialUrl, request, method) {
  let currentUrl = initialUrl;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
    const headers = buildUpstreamHeaders(request, currentUrl.hostname.toLowerCase());
    const response = await fetch(currentUrl.toString(), {
      method,
      headers,
      redirect: 'manual',
      signal: request.signal
    });

    if (response.status >= 300 && response.status < 400) {
      const location = response.headers.get('location');
      if (!location) return response;
      const nextUrl = new URL(location, currentUrl);
      const checked = validateRedirectHopUrl(nextUrl.toString());
      if (!checked.ok) {
        return Response.json({ error: checked.error }, { status: 403 });
      }
      // Cancel unused redirect body stream before following next hop
      await response.body?.cancel().catch(() => {});
      currentUrl = checked.url;
      continue;
    }

    return response;
  }

  return Response.json({ error: 'Too many upstream redirects' }, { status: 502 });
}

async function handleProxy(request, method) {
  try {
    const extracted = extractRawTarget(request.url);
    if (extracted.health) {
      return Response.json(
        {
          ok: true,
          service: 'flowstrap-gh-proxy',
          region: process.env.VERCEL_REGION || 'local'
        },
        {
          status: 200,
          headers: { 'Cache-Control': 'no-store' }
        }
      );
    }

    const validated = validateInitialTargetUrl(extracted.rawTarget);
    if (!validated.ok) {
      return Response.json(
        { error: validated.error },
        { status: 403, headers: { 'Cache-Control': 'no-store' } }
      );
    }

    const upstream = await fetchFollowingVerifiedRedirects(validated.url, request, method);
    if (upstream.headers.get('content-type')?.includes('application/json') && upstream.status === 403 && !upstream.headers.has('x-ratelimit-limit')) {
      return upstream;
    }

    const outHeaders = new Headers();
    for (const key of PASSTHROUGH_RESPONSE_HEADERS) {
      const val = upstream.headers.get(key);
      if (val) outHeaders.set(key, val);
    }
    outHeaders.set('X-Flowstrap-Proxy', 'vercel');
    outHeaders.set('X-Content-Type-Options', 'nosniff');
    outHeaders.set('Access-Control-Allow-Origin', '*');

    if (upstream.status === 200 || upstream.status === 206 || upstream.status === 304) {
      const cc = computeCacheControl(validated.url);
      outHeaders.set('Cache-Control', cc);
      outHeaders.set('Vercel-CDN-Cache-Control', cc);
      outHeaders.set('CDN-Cache-Control', cc);
    } else {
      outHeaders.set('Cache-Control', 'no-store');
    }

    return new Response(method === 'HEAD' ? null : upstream.body, {
      status: upstream.status,
      headers: outHeaders
    });
  } catch (err) {
    console.error('[flowstrap-gh-proxy] upstream error:', err);
    return Response.json(
      { error: 'Upstream fetch failed' },
      { status: 502, headers: { 'Cache-Control': 'no-store' } }
    );
  }
}

export async function GET(request) {
  return handleProxy(request, 'GET');
}

export async function HEAD(request) {
  return handleProxy(request, 'HEAD');
}
