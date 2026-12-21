import assert from 'node:assert/strict';
import test from 'node:test';
import { BANNER_RATIOS, CHANNEL_PRESETS, bannerPalette, detectChannelFromVersion, renderBannerSvg } from '../scripts/release-banner.js';
import { withUpdateBanner } from '../scripts/publish-release-banner.mjs';

const { Hct } = await import(new URL('hct/hct.js', import.meta.resolve('@material/material-color-utilities')));
const daily = '0.1.6-alpha+daily.62.1.2026-12-21';
const retry = '0.1.6-alpha+daily.62.2.2026-12-21';
const versions = { daily, alpha: '0.1.6-alpha', stable: '1.0.0' };

test('installed build metadata takes priority over a prerelease base', () => {
  for (const [channel, version] of Object.entries(versions)) assert.equal(detectChannelFromVersion(version), channel);
  assert.equal(detectChannelFromVersion('v1.2.3+win.daily.100.2.2026-12-21'), 'daily');
  assert.equal(detectChannelFromVersion('v0.1.5-daily.20261221'), 'daily');
  assert.equal(detectChannelFromVersion('1.0.0-alpha.4+2026-12-21'), 'alpha');
  assert.equal(detectChannelFromVersion('1.0.0+2026-12-21'), 'stable');
});

test('same-day Daily attempts are distinct on the artwork and retain full versions in the label', () => {
  const base = { channel: 'daily', palette: bannerPalette(Hct, 'daily') };
  const svg = renderBannerSvg({ ...base, fromVersion: daily, toVersion: retry });
  assert.ok(svg.includes(`${daily} → ${retry}`));
  assert.match(svg, />12\.21 #62<\/text>/);
  assert.match(svg, />12\.21 #62\.2<\/text>/);
  assert.match(renderBannerSvg({ ...base, version: retry }), />2026\.12\.21 #62\.2<\/text>/);
  assert.match(renderBannerSvg({ ...base, toVersion: daily }), />2026\.12\.21 #62<\/text>/);
});

function luminance(hex) {
  const [r, g, b] = hex.slice(1).match(/../g).map(component => {
    const s = parseInt(component, 16) / 255;
    return s <= .04045 ? s / 12.92 : ((s + .055) / 1.055) ** 2.4;
  });
  return .2126 * r + .7152 * g + .0722 * b;
}
function contrast(a, b) {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + .05) / (low + .05);
}

for (const [channel, version] of Object.entries(versions)) {
  for (const scheme of ['dark', 'light']) {
    test(`${channel} / ${scheme}: themed current and update artwork`, () => {
      const palette = bannerPalette(Hct, channel, { scheme, color: '#00AEC9' });
      const alternate = bannerPalette(Hct, channel, { scheme, color: '#BE123C' });
      assert.notDeepEqual(palette, alternate);
      assert.equal(luminance(palette.text) > luminance(palette.leftCard), scheme === 'dark');
      const high = bannerPalette(Hct, channel, { scheme, color: '#00AEC9', contrast: 'high' });
      assert.ok(contrast(high.leftCard, high.text) > contrast(palette.leftCard, palette.text));
      for (const p of [palette, alternate, high, bannerPalette(Hct, channel, { scheme, variant: 'monochrome' })]) {
        for (const hex of Object.values(p)) assert.match(hex, /^#[a-f0-9]{6}$/i);
        assert.ok(contrast(p.leftCard, p.text) >= 4.5);
        assert.ok(contrast(p.ribbonBg, p.ribbonText) >= 4.5);
      }
      for (const [ratio, size] of Object.entries(BANNER_RATIOS)) {
        for (const current of [true, false]) {
          const options = current ? { version } : { fromVersion: '0.1.5-alpha', toVersion: version };
          const svg = renderBannerSvg({ channel, palette, ratio, ...options });
          assert.ok(svg.includes(`viewBox="0 0 ${size.width} ${size.height}"`));
          assert.ok(svg.includes(`data-mode="${current ? 'current' : 'update'}"`));
          assert.ok(svg.includes(current ? CHANNEL_PRESETS[channel].categoryTitle : CHANNEL_PRESETS[channel].title));
          assert.ok(svg.includes(`rotate(15)`));
          assert.doesNotMatch(svg, /<style|\sid=|\shref=|NaN|Infinity/);
        }
      }
    });
  }
}

test('external version labels are text, never SVG or HTML', () => {
  const input = '"><script>1</script>&';
  const base = { channel: 'alpha', palette: bannerPalette(Hct, 'alpha') };
  const svg = renderBannerSvg({ ...base, fromVersion: input, toVersion: '<foreignObject/>' });
  assert.doesNotMatch(svg, /<script|<foreignObject/i);
  assert.ok(svg.includes('&quot;&gt;&lt;script&gt;1&lt;/script&gt;&amp;'));
  assert.throws(() => renderBannerSvg({ ...base, toVersion: '1.0.0', channel: '__proto__' }));
  assert.throws(() => renderBannerSvg(base));
});

test('release artwork is idempotent and preserves both generated and edited notes', () => {
  const repo = 'Flowstrap/Flowstrap';
  const notes = '## 新功能\r\n\r\n* 原文 **不变**\r\n';
  const insert = (text, tag = 'v0.1.6-alpha') => withUpdateBanner(text, repo, tag);
  const once = insert(notes);
  assert.ok(once.endsWith(notes));
  assert.ok(once.includes('media="(prefers-color-scheme: dark)"'));
  for (const scheme of ['dark', 'light']) {
    assert.ok(once.includes(`https://github.com/${repo}/releases/download/v0.1.6-alpha/flowstrap-update-${scheme}.png`));
  }
  assert.equal(insert(once), once);
  assert.equal(insert('前言\n' + once, 'v1.0.0'), '前言\n' + insert(notes, 'v1.0.0'));
  assert.throws(() => insert(notes, 'v1.0.0/invalid'));
  assert.throws(() => insert('<!-- flowstrap:update-banner -->\n' + notes));
  assert.throws(() => insert('<!-- /flowstrap:update-banner -->\n' + notes));
  assert.throws(() => insert(once + once));
});
