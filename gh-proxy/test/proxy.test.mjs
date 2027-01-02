import test from 'node:test';
import assert from 'node:assert/strict';
import {
  computeCacheControl,
  normalizeTargetUrl,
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
    validateInitialTargetUrl('https://api.github.com/repos/Flowstrap/Flowstrap-Mobile/actions/artifacts/12345/zip').ok,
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
  assert.equal(validateInitialTargetUrl('https://clientsettings.roblox.com/v2/settings/application/PCDesktopClient').ok, false);
  assert.equal(validateInitialTargetUrl('https://setup.rbxcdn.com/other.zip').ok, false);
  assert.equal(validateInitialTargetUrl('https://github.com/other/repo/releases/download/v1/x.bin').ok, false);
  assert.equal(validateInitialTargetUrl('https://evil.example.com/payload.apk').ok, false);
  assert.equal(validateInitialTargetUrl('https://objects.githubusercontent.com/direct-hit').ok, false);
  assert.equal(validateInitialTargetUrl('https://github.com/Flowstrap/Flowstrap/releases/download/../secret').ok, false);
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
});
