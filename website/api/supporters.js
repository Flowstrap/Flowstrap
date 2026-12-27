import { createHash } from 'node:crypto';

export async function readSupporters(env, request = fetch) {
  const { AFDIAN_USER_ID: user_id, AFDIAN_TOKEN: token } = env;
  if (!user_id || !token) return { status: 'unconfigured', names: [] };
  const hidden = new Set((env.AFDIAN_HIDDEN_IDS || '').split(/[,\s]+/));
  const anonymous = flag => flag != null && ![false, 0, '0'].includes(flag);
  const names = new Map();
  const signal = AbortSignal.timeout(8000);
  for (let page = 1; page <= 50; page++) {
    const params = JSON.stringify({ page });
    const ts = Math.floor(Date.now() / 1000);
    const sign = createHash('md5').update(token + 'params' + params + 'ts' + ts + 'user_id' + user_id).digest('hex');
    const res = await request('https://afdian.com/api/open/query-sponsor', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ user_id, params, ts, sign }), redirect: 'error', signal,
    });
    if (!res.ok) throw Error('Sponsor request failed');
    const { ec, data } = await res.json();
    if (ec !== 200 || !Number.isInteger(data?.total_page) || data.total_page < 0 ||
        !(Array.isArray(data.list) || (data.total_count === 0 && data.list == null))) {
      throw Error('Invalid sponsor response');
    }
    for (const row of data.list || []) {
      const user = row?.user;
      if (!user?.user_id || hidden.has(user.user_id) || anonymous(row.is_anonymous) || anonymous(user.is_anonymous) ||
          typeof user.name !== 'string') continue;
      const name = user.name.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,'').trim();
      if (name && name.length <= 128) names.set(user.user_id, name);
    }
    if (page >= data.total_page) return { status: 'ready', names: [...names.values()].sort() };
  }
  throw Error('Too many sponsor pages');
}

let pending;
export default async function supporters(req, res) {
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Cache-Control', 'no-store');
  if (!['GET','HEAD'].includes(req.method)) {
    res.setHeader('Allow','GET, HEAD');
    res.statusCode = 405;
    return res.end();
  }
  try {
    pending ??= readSupporters(process.env).finally(() => { pending = undefined; });
    const result = await pending;
    if (result.status === 'ready') res.setHeader('Vercel-CDN-Cache-Control', 'public, s-maxage=300');
    res.end(req.method === 'HEAD' ? undefined : JSON.stringify(result));
  } catch {
    res.statusCode = 502;
    res.end(req.method === 'HEAD' ? undefined : JSON.stringify({ status:'error', names:[] }));
  }
}
