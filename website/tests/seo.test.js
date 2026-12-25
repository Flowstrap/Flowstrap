import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { renderPage } from '../src/components/page.js';
import {
  INDEXNOW_KEY,
  SITE_PAGES,
  buildIndexNowPayload,
  buildRobotsTxt,
  buildSitemapXml,
  resolveSiteOrigin,
} from '../src/seo.js';

const origin = 'https://flowstrap.example.com';

test('resolveSiteOrigin prioritizes SITE_URL and normalizes Vercel hostnames', () => {
  assert.equal(resolveSiteOrigin({ SITE_URL: 'https://flowstrap.example.com/extra/' }), origin);
  assert.equal(resolveSiteOrigin({ VERCEL_PROJECT_PRODUCTION_URL: 'flowstrap.vercel.app' }), 'https://flowstrap.vercel.app');
  assert.equal(resolveSiteOrigin({}), '');
});

test('buildRobotsTxt disallows API routes and includes sitemap when origin is set', () => {
  const prod = buildRobotsTxt(origin);
  assert.match(prod, /^User-agent: \*\nAllow: \/\nDisallow: \/api\/\n\nSitemap: https:\/\/flowstrap\.example\.com\/sitemap\.xml\n$/);

  const local = buildRobotsTxt('');
  assert.match(local, /^User-agent: \*\nAllow: \/\nDisallow: \/api\/\n$/);
  assert.doesNotMatch(local, /Sitemap:/);
});

test('buildSitemapXml outputs all 14 bilingual URLs with bidirectional hreflang and lastmod', () => {
  const xml = buildSitemapXml(origin);
  assert.match(xml, /^<\?xml version="1\.0" encoding="UTF-8"\?>/);
  assert.match(xml, /xmlns:xhtml="http:\/\/www\.w3\.org\/1999\/xhtml"/);

  const locs = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map(m => m[1]);
  assert.equal(locs.length, SITE_PAGES.length * 2);
  assert.equal(new Set(locs).size, SITE_PAGES.length * 2);

  for (const { slug } of SITE_PAGES) {
    const zhUrl = `${origin}/${slug}`;
    const enUrl = `${origin}/en/${slug}`;
    assert.ok(locs.includes(zhUrl), `missing ${zhUrl}`);
    assert.ok(locs.includes(enUrl), `missing ${enUrl}`);
    assert.match(xml, new RegExp(`hreflang="zh-CN" href="${zhUrl.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"`));
    assert.match(xml, new RegExp(`hreflang="en" href="${enUrl.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"`));
    assert.match(xml, new RegExp(`hreflang="x-default" href="${zhUrl.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"`));
  }

  const dates = [...xml.matchAll(/<lastmod>(\d{4}-\d{2}-\d{2})<\/lastmod>/g)];
  assert.equal(dates.length, SITE_PAGES.length * 2);
  assert.equal(buildSitemapXml(''), '');
});

test('IndexNow verification file and payload match all 14 site URLs', () => {
  const keyFile = readFileSync(new URL(`../public/${INDEXNOW_KEY}.txt`, import.meta.url), 'utf8');
  assert.equal(keyFile, INDEXNOW_KEY);

  const payload = buildIndexNowPayload(origin);
  assert.equal(payload.host, 'flowstrap.example.com');
  assert.equal(payload.key, INDEXNOW_KEY);
  assert.equal(payload.keyLocation, `${origin}/${INDEXNOW_KEY}.txt`);
  assert.equal(payload.urlList.length, SITE_PAGES.length * 2);
  assert.ok(payload.urlList.includes(`${origin}/`));
  assert.ok(payload.urlList.includes(`${origin}/en/mobile/download/`));
  assert.equal(buildIndexNowPayload(''), null);
});

test('every rendered page includes SEO meta tags, canonical, hreflang, and valid JSON-LD', () => {
  for (const language of ['zh', 'en']) {
    for (const { page, slug } of SITE_PAGES) {
      const html = renderPage(language, page, origin);
      const expectedUrl = `${origin}${language === 'zh' ? '/' : '/en/'}${slug}`;

      assert.match(html, /<meta name="robots" content="index, follow, max-image-preview:large, max-snippet:-1, max-video-preview:-1">/);
      assert.ok(html.includes(`<link rel="canonical" href="${expectedUrl}">`), `${language}:${page} canonical`);
      assert.ok(html.includes(`<meta property="og:url" content="${expectedUrl}">`), `${language}:${page} og:url`);
      assert.ok(html.includes(`<meta property="og:locale:alternate" content="${language === 'zh' ? 'en_US' : 'zh_CN'}">`));
      assert.match(html, /<meta property="og:image:alt" content="[^"]+">/);
      assert.match(html, /<meta name="twitter:title" content="[^"]+">/);
      assert.match(html, /<meta name="twitter:description" content="[^"]+">/);
      assert.match(html, /<meta name="twitter:image" content="https:\/\/flowstrap\.example\.com\/brand\/share\.png">/);

      const descMatch = html.match(/<meta name="description" content="([^"]+)">/);
      assert.ok(descMatch && descMatch[1].length >= 30, `${language}:${page} description too short`);

      const ldMatch = html.match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/);
      assert.ok(ldMatch, `${language}:${page} missing JSON-LD`);
      assert.doesNotMatch(ldMatch[1], /</, `${language}:${page} unescaped HTML in JSON-LD`);

      const data = JSON.parse(ldMatch[1]);
      assert.equal(data['@context'], 'https://schema.org');
      assert.ok(Array.isArray(data['@graph']) && data['@graph'].length >= 2);
      const types = new Set(data['@graph'].map(node => node['@type']));

      if (page === 'home') {
        assert.ok(types.has('WebSite'));
        assert.ok(types.has('SoftwareApplication'));
        assert.ok(types.has('FAQPage'));
        const faq = data['@graph'].find(node => node['@type'] === 'FAQPage');
        assert.ok(faq.mainEntity.length >= 5);
        for (const item of faq.mainEntity) {
          assert.doesNotMatch(item.acceptedAnswer.text, /\{\w+\}/, 'FAQ answer must not contain raw template tokens');
        }
      } else {
        assert.ok(types.has('WebPage'));
        assert.ok(types.has('BreadcrumbList'));
      }
      if (page === 'download' || page === 'mobile' || page === 'mobile/download') {
        assert.ok(types.has('SoftwareApplication'));
      }
      if (page === 'mobile/guide') {
        assert.ok(types.has('FAQPage'));
      }
    }
  }
});
