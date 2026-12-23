import { test } from 'node:test';
import assert from 'node:assert/strict';
import mobileRelease, { selectMobileRelease, selectMobileDaily } from '../api/mobile-release.js';

const repo = 'Flowstrap/Flowstrap-Mobile';
const releases = `https://github.com/${repo}/releases`;
const tag = 'v1.0.0';
const universalName = 'flowstrap-universal-v1.0.0.apk';
const armName = 'flowstrap-arm64-v8a-v1.0.0.apk';
const published = '2026-12-20T08:00:00Z';
const sha256 = 'c5'.repeat(32);

const mkAsset = (name, extra = {}) => ({
  name,
  size: 18456789,
  state: 'uploaded',
  browser_download_url: `${releases}/download/${tag}/${name}`,
  digest: `sha256:${sha256}`,
  ...extra,
});

const stableFixture = {
  tag_name: tag,
  published_at: published,
  prerelease: false,
  draft: false,
  assets: [mkAsset(armName), mkAsset(universalName)],
};

const dailyArtifact = (id, name, created, extra = {}) => ({
  id,
  name,
  size_in_bytes: 13534779,
  expired: false,
  created_at: created,
  digest: `sha256:${sha256}`,
  workflow_run: { id: 51445959834, head_branch: 'main' },
  ...extra,
});

test('selectMobileRelease prefers universal signed APK and validates download origin', () => {
  assert.deepEqual(selectMobileRelease(stableFixture), {
    status: 'ready',
    tag,
    published,
    page: `${releases}/tag/${tag}`,
    name: universalName,
    bytes: 18456789,
    url: `${releases}/download/${tag}/${universalName}`,
    sha256,
  });

  for (const digest of [undefined, 'bad', 'sha256:1234']) {
    assert.equal(selectMobileRelease({ ...stableFixture, assets: [mkAsset(universalName, { digest })] }).sha256, null);
  }
});

test('selectMobileRelease rejects drafts, wrong channel, unsigned/debug APKs and foreign URLs', () => {
  assert.equal(selectMobileRelease({ ...stableFixture, draft: true }).status, 'unpublished');
  assert.equal(selectMobileRelease({ ...stableFixture, prerelease: true }).status, 'unpublished');
  for (const bad of [
    mkAsset('flowstrap-unsigned-v1.0.0.apk'),
    mkAsset('flowstrap-debug-v1.0.0.apk'),
    mkAsset('other-app.apk'),
    mkAsset(universalName, { state: 'starter' }),
    mkAsset(universalName, { size: 0 }),
    mkAsset(universalName, { browser_download_url: `https://example.org/${universalName}` }),
    mkAsset(universalName, { browser_download_url: `${releases}/download/v9/${universalName}` }),
  ]) {
    assert.equal(selectMobileRelease({ ...stableFixture, assets: [bad] }).status, 'missing');
  }
  assert.throws(() => selectMobileRelease({ ...stableFixture, tag_name: '../escape' }));
});

test('selectMobileDaily selects newest unexpired main artifact and ignores PR or expired items', () => {
  const payload = {
    artifacts: [
      dailyArtifact(1, 'flowstrap-android-v0.1.0-alpha.1+daily.20.1.2026-12-23', '2026-12-23T10:00:00Z'),
      dailyArtifact(2, 'flowstrap-android-v0.1.0-alpha.1+daily.25.1.2026-12-24', '2026-12-24T05:00:00Z', { expired: true }),
      dailyArtifact(3, 'flowstrap-android-v0.1.0-alpha.1+pr.99.2026-12-24', '2026-12-24T06:00:00Z', {
        workflow_run: { id: 9, head_branch: 'feature/test' },
      }),
      dailyArtifact(4, 'flowstrap-android-v0.1.0-alpha.1+daily.23.1.2026-12-24', '2026-12-23T21:53:50Z'),
      dailyArtifact(5, 'unrelated-artifact', '2026-12-24T07:00:00Z'),
    ],
  };
  assert.deepEqual(selectMobileDaily(payload), {
    status: 'ready',
    tag: 'v0.1.0-alpha.1+daily.23.1.2026-12-24',
    name: 'flowstrap-android-v0.1.0-alpha.1+daily.23.1.2026-12-24.zip',
    published: '2026-12-23T21:53:50Z',
    bytes: 13534779,
    url: `https://nightly.link/${repo}/actions/artifacts/4.zip`,
    page: `https://github.com/${repo}/actions/runs/51445959834`,
    sha256,
    archive: true,
  });
  assert.equal(selectMobileDaily({ artifacts: [payload.artifacts[1], payload.artifacts[2]] }), null);
  assert.throws(() => selectMobileDaily({}));
});

const run = async (t, {
  method = 'GET',
  stableStatus = 200,
  stableBody = stableFixture,
  listStatus = 200,
  listBody = [],
  artifactsStatus = 200,
  artifactsBody = { artifacts: [] },
} = {}) => {
  const mocked = t.mock.method(globalThis, 'fetch', async url => {
    if (url === `https://api.github.com/repos/${repo}/releases/latest`) {
      if (!stableStatus) throw Error('offline');
      return Response.json(stableBody, { status: stableStatus });
    }
    if (url === `https://api.github.com/repos/${repo}/releases?per_page=20`) {
      if (!listStatus) throw Error('offline');
      return Response.json(listBody, { status: listStatus });
    }
    assert.equal(url, `https://api.github.com/repos/${repo}/actions/artifacts?per_page=20`);
    if (!artifactsStatus) throw Error('offline');
    return Response.json(artifactsBody, { status: artifactsStatus });
  });
  const res = {
    statusCode: 200,
    headers: {},
    setHeader(name, value) { this.headers[name] = value; },
    end(data) { this.body = data && JSON.parse(data); },
  };
  await mobileRelease({ method }, res);
  res.calls = mocked.mock.callCount();
  mocked.mock.restore();
  return res;
};

test('serves combined stable, preview and daily channels with CDN cache only on full success', async t => {
  const previewTag = 'v1.1.0-alpha.1';
  const previewName = 'flowstrap-universal-v1.1.0-alpha.1.apk';
  const previewRelease = {
    tag_name: previewTag,
    published_at: '2026-12-22T12:00:00Z',
    prerelease: true,
    draft: false,
    assets: [{
      ...mkAsset(previewName),
      browser_download_url: `${releases}/download/${previewTag}/${previewName}`,
    }],
  };
  const daily = dailyArtifact(7, 'flowstrap-android-v0.1.0-alpha.1+daily.24.1.2026-12-24', '2026-12-24T01:00:00Z');
  const full = await run(t, { listBody: [previewRelease], artifactsBody: { artifacts: [daily] } });
  assert.equal(full.statusCode, 200);
  assert.equal(full.body.status, 'ready');
  assert.equal(full.body.preview.tag, previewTag);
  assert.equal(full.body.daily.url, `https://nightly.link/${repo}/actions/artifacts/7.zip`);
  assert.equal(full.headers['Vercel-CDN-Cache-Control'], 'public, s-maxage=300');

  const dailyOnly = await run(t, { stableStatus: 404, stableBody: {}, artifactsBody: { artifacts: [daily] } });
  assert.equal(dailyOnly.statusCode, 200);
  assert.equal(dailyOnly.body.status, 'unpublished');
  assert.equal(dailyOnly.body.daily.archive, true);
  assert.equal(dailyOnly.headers['Vercel-CDN-Cache-Control'], 'public, s-maxage=300');

  const partial = await run(t, { stableStatus: 503, stableBody: {}, artifactsBody: { artifacts: [daily] } });
  assert.equal(partial.statusCode, 200);
  assert.equal(partial.body.daily.archive, true);
  assert.equal(partial.headers['Cache-Control'], 'no-store');

  const outage = await run(t, { stableStatus: 404, stableBody: {}, artifactsStatus: 429, artifactsBody: {} });
  assert.equal(outage.statusCode, 502);
  assert.deepEqual(outage.body, { status: 'error' });
  assert.equal(outage.headers['Cache-Control'], 'no-store');
});

test('allows only GET and HEAD', async t => {
  const head = await run(t, { method: 'HEAD' });
  assert.equal(head.body, undefined);
  const post = await run(t, { method: 'POST' });
  assert.equal(post.statusCode, 405);
  assert.equal(post.calls, 0);
});
