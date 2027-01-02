import test from 'node:test';
import assert from 'node:assert/strict';
import {
  computeCacheControl,
  normalizeTargetUrl,
  resolveActionsArtifactFallback,
  validateInitialTargetUrl,
  validateRedirectHopUrl
} from '../api/lib/allowlist.mjs';

test('normalizes collapsed CDN https:/ path prefixes', () => {
  assert.equal(
    normalizeTargetUrl('/https:/github.com/Flowstrap/Flowstrap-Mobile/releases/download/v0.1.4/app.apk'),
    'https://github.com/Flowstrap/Flowstrap-Mobile/releases/download/v0.1.4/app.apk'
  );
  assert.equal(
    normalizeTargetUrl('https://github.com/Flowstrap/Flowstrap/releases/download/v1.0.0/setup.exe'),
    'https://github.com/Flowstrap/Flowstrap/releases/download/v1.0.0/setup.exe'
  );
  assert.equal(normalizeTargetUrl('http://github.com/Flowstrap/Flowstrap/releases/download/v1/a.exe'), null);
});

test('allows Flowstrap repos and marketplace, rejects unrelated open-proxy targets', () => {
  assert.equal(
    validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap-Mobile/releases/download/v0.1.4/flowstrap.apk').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://raw.githubusercontent.com/klikos-modloader/marketplace/abcdef1234567890abcdef1234567890abcdef12/mods/pack.zip').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap-Mobile/releases').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=20').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap-Mobile/actions/artifacts/12345/zip').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://nightly.link/Flowstrap/Flowstrap/actions/artifacts/18457215741.zip').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://nightly.link/Flowstrap/Flowstrap-Mobile/actions/artifacts/17819970181.zip').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap/releases.atom').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap/actions/workflows/ci.yml?query=branch%3Amain').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap/actions/runs/53277581572').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repositories/520583586/git/trees/HEAD?recursive=1').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repositories/1320240172/git/blobs/abcdef1234567890abcdef1234567890abcdef12').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://raw.githubusercontent.com/google/fonts/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://api.github.com/repos/Yatmt/CRD-APK/releases?per_page=10').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://github.com/Yatmt/CRD-APK/releases/download/2.750.2046/roblox.apk').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://clientsettings.roblox.com/v2/client-version/WindowsStudio64/channel/zlive').ok,
    true
  );
  assert.equal(
    validateInitialTargetUrl('https://setup.rbxcdn.com/DeployHistory.txt').ok,
    true
  );

  // Blocked open-proxy targets
  assert.equal(validateInitialTargetUrl('https://nightly.link/other/repo/actions/artifacts/123.zip').ok, false);
  assert.equal(validateInitialTargetUrl('https://api.github.com/repositories/999999/git/trees/HEAD').ok, false);
  assert.equal(validateInitialTargetUrl('https://raw.githubusercontent.com/google/fonts/main/ofl/inter/Inter.ttf').ok, false);
  assert.equal(validateInitialTargetUrl('https://clientsettings.roblox.com/v2/settings/application/PCDesktopClient').ok, false);
  assert.equal(validateInitialTargetUrl('https://setup.rbxcdn.com/other.zip').ok, false);
  assert.equal(validateInitialTargetUrl('https://github.com/other/repo/releases/download/v1/x.bin').ok, false);
  assert.equal(validateInitialTargetUrl('https://evil.example.com/payload.apk').ok, false);
  assert.equal(validateInitialTargetUrl('https://objects.githubusercontent.com/direct-hit').ok, false);
  assert.equal(validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap/releases/download/../secret').ok, false);
});

test('resolves Flowstrap Actions artifact zip API URLs to nightly.link fallback', () => {
  const apiZip = validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap/actions/artifacts/18457215741/zip').url;
  assert.equal(
    resolveActionsArtifactFallback(apiZip)?.toString(),
    'https://nightly.link/Flowstrap/Flowstrap/actions/artifacts/18457215741.zip'
  );
  const mobileZip = validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap-Mobile/actions/artifacts/17819970181/zip').url;
  assert.equal(
    resolveActionsArtifactFallback(mobileZip)?.toString(),
    'https://nightly.link/Flowstrap/Flowstrap-Mobile/actions/artifacts/17819970181.zip'
  );
  const apiList = validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap/actions/artifacts').url;
  assert.equal(resolveActionsArtifactFallback(apiList), null);
});

test('validates GitHub release & actions redirect hops', () => {
  assert.equal(validateRedirectHopUrl('https://release-assets.githubusercontent.com/github-production-release-asset/1').ok, true);
  assert.equal(validateRedirectHopUrl('https://objects.githubusercontent.com/github-production-release-asset/1').ok, true);
  assert.equal(validateRedirectHopUrl('https://productionresultssa12.blob.core.windows.net/actions/artifact.zip').ok, true);
  assert.equal(validateRedirectHopUrl('https://attacker.example.com/evil.apk').ok, false);
});

test('assigns immutable cache headers to release assets and short cache to API', () => {
  const rel = validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap-Mobile/releases/download/v0.1.4/app.apk').url;
  assert.match(computeCacheControl(rel), /immutable/);
  const api = validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap-Mobile/releases').url;
  assert.match(computeCacheControl(api), /s-maxage=60/);
  const zip = validateInitialTargetUrl('https://nightly.link/Flowstrap/Flowstrap/actions/artifacts/18457215741.zip').url;
  assert.match(computeCacheControl(zip), /s-maxage=86400, immutable/);
  const apiZip = validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap/actions/artifacts/18457215741/zip').url;
  assert.match(computeCacheControl(apiZip), /s-maxage=86400, immutable/);
  const blob = validateInitialTargetUrl('https://api.github.com/repositories/520583586/git/blobs/abcdef1234567890abcdef1234567890abcdef12').url;
  assert.match(computeCacheControl(blob), /immutable/);
  const rblx = validateInitialTargetUrl('https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer').url;
  assert.match(computeCacheControl(rblx), /s-maxage=30/);
  const hist = validateInitialTargetUrl('https://setup.rbxcdn.com/DeployHistory.txt').url;
  assert.match(computeCacheControl(hist), /s-maxage=300/);
});
