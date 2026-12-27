import { history } from './locales/changelog.js';
import { mobileCopy, mobileHistory } from './locales/mobile.js';
import { zh } from './locales/zh.js';
import { en } from './locales/en.js';

const desktopRepo = 'https://github.com/Flowstrap/Flowstrap';
const mobileRepo = 'https://github.com/Flowstrap/Flowstrap-Mobile';
const communityGithub = 'https://github.com/Flowstrap';
const qqGroup = 'https://qm.qq.com/q/bBTqDm2XL2';
const afdian = 'https://afdian.com/a/Yatmt';
const gpl3License = 'https://www.gnu.org/licenses/gpl-3.0.html';
const hrefs = { zh: '/', en: '/en/' };

export const INDEXNOW_KEY = '4eda67e35922460faf8be6f106e6da50';
export const INDEXNOW_ENDPOINT = 'https://api.indexnow.org/indexnow';

export const SITE_PAGES = [
  { page: 'home', slug: '', area: 'home' },
  { page: 'download', slug: 'download/', area: 'desktop' },
  { page: 'about', slug: 'about/', area: 'desktop' },
  { page: 'mobile/about', slug: 'mobile/about/', area: 'mobile' },
  { page: 'changelog', slug: 'changelog/', area: 'desktop' },
  { page: 'mobile', slug: 'mobile/', area: 'mobile' },
  { page: 'mobile/download', slug: 'mobile/download/', area: 'mobile' },
  { page: 'mobile/guide', slug: 'mobile/guide/', area: 'mobile' },
  { page: 'mobile/changelog', slug: 'mobile/changelog/', area: 'mobile' },
];

export function escapeAttr(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');
}

function escapeXml(value) {
  return escapeAttr(value).replaceAll("'", '&apos;');
}

export function normalizeOrigin(raw) {
  if (!raw || typeof raw !== 'string') return '';
  const trimmed = raw.trim();
  if (!trimmed) return '';
  try {
    const withProtocol = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
    return new URL(withProtocol).origin;
  } catch {
    return '';
  }
}

export function resolveSiteOrigin(env = {}) {
  return normalizeOrigin(env.SITE_URL || env.VERCEL_PROJECT_PRODUCTION_URL || '');
}

function latestDate(items) {
  return items
    .map(item => item?.date)
    .filter(date => typeof date === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(date))
    .sort()
    .at(-1) || '';
}

export function getContentDates() {
  const desktop = latestDate(history);
  const mobile = latestDate(mobileHistory);
  const home = [desktop, mobile].filter(Boolean).sort().at(-1) || '';
  return { home, desktop, mobile };
}

export function getSiteUrls(origin) {
  const base = normalizeOrigin(origin);
  if (!base) return [];
  return SITE_PAGES.flatMap(({ slug }) => [`${base}/${slug}`, `${base}/en/${slug}`]);
}

export function buildIndexNowPayload(origin, key = INDEXNOW_KEY) {
  const base = normalizeOrigin(origin);
  if (!base || !key) return null;
  const { host } = new URL(base);
  return {
    host,
    key,
    keyLocation: `${base}/${key}.txt`,
    urlList: getSiteUrls(base),
  };
}

export function buildSitemapXml(origin) {
  const base = normalizeOrigin(origin);
  if (!base) return '';
  const dates = getContentDates();
  const entries = [];

  for (const { slug, area } of SITE_PAGES) {
    const lastmod = dates[area];
    const zhUrl = `${base}/${slug}`;
    const enUrl = `${base}/en/${slug}`;
    for (const loc of [zhUrl, enUrl]) {
      entries.push([
        '  <url>',
        `    <loc>${escapeXml(loc)}</loc>`,
        lastmod ? `    <lastmod>${lastmod}</lastmod>` : '',
        `    <xhtml:link rel="alternate" hreflang="zh-CN" href="${escapeXml(zhUrl)}"/>`,
        `    <xhtml:link rel="alternate" hreflang="en" href="${escapeXml(enUrl)}"/>`,
        `    <xhtml:link rel="alternate" hreflang="x-default" href="${escapeXml(zhUrl)}"/>`,
        '  </url>',
      ].filter(Boolean).join('\n'));
    }
  }

  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">',
    ...entries,
    '</urlset>',
    '',
  ].join('\n');
}

export function buildRobotsTxt(origin) {
  const base = normalizeOrigin(origin);
  const lines = [
    'User-agent: *',
    'Allow: /',
    'Disallow: /api/',
  ];
  if (base) {
    lines.push('', `Sitemap: ${base}/sitemap.xml`);
  }
  return `${lines.join('\n')}\n`;
}

export function plainInlineText(text, t) {
  const replacements = {
    overlay: 'Alt + F',
    save: 'Alt + Shift + S',
    fallback: 'Alt + Shift + F',
    guide: t.guide,
    issues: 'GitHub Issues',
    discussions: 'GitHub Discussions',
    pulls: 'Pull Request',
    afdian: t.afdian,
    author: 'GitHub (@Flowstrap)',
    qq: t.qqGroup,
    download: t.downloadLink,
  };
  return text.replace(/\{(\w+)\}/g, (_, key) => replacements[key] ?? '');
}

function compact(obj) {
  return Object.fromEntries(
    Object.entries(obj).filter(([, value]) => value !== undefined && value !== '' && value !== null),
  );
}

function makeAuthorNode() {
  return {
    '@type': 'Organization',
    '@id': `${communityGithub}#organization`,
    name: 'Flowstrap Community',
    url: communityGithub,
    sameAs: [communityGithub, afdian, qqGroup],
  };
}

function makeBreadcrumbs(language, page, origin, t) {
  if (page === 'home' || !origin) return null;
  const home = hrefs[language];
  const items = [{ name: 'Flowstrap', item: `${origin}${home}` }];
  if (page === 'about') {
    items.push({ name: t.about, item: origin + home + 'about/' });
  } else if (page === 'download') {
    items.push({ name: t.download, item: `${origin}${home}download/` });
  } else if (page === 'changelog') {
    items.push({ name: t.changelog, item: `${origin}${home}changelog/` });
  } else if (page.startsWith('mobile')) {
    items.push({ name: 'Flowstrap Mobile', item: `${origin}${home}mobile/` });
    if (page === 'mobile/about') {
      items.push({ name: t.about, item: origin + home + 'mobile/about/' });
    } else if (page === 'mobile/download') {
      items.push({ name: t.download, item: `${origin}${home}mobile/download/` });
    } else if (page === 'mobile/guide') {
      items.push({ name: t.guide, item: `${origin}${home}mobile/guide/` });
    } else if (page === 'mobile/changelog') {
      items.push({ name: t.changelog, item: `${origin}${home}mobile/changelog/` });
    }
  }

  return {
    '@type': 'BreadcrumbList',
    itemListElement: items.map((entry, index) => ({
      '@type': 'ListItem',
      position: index + 1,
      name: entry.name,
      item: entry.item,
    })),
  };
}

function makeDesktopApp(language, origin, t) {
  const home = hrefs[language];
  const latestRelease = history.find(item => !item.run);
  return compact({
    '@type': 'SoftwareApplication',
    '@id': `${desktopRepo}#software`,
    name: 'Flowstrap',
    description: t.description,
    applicationCategory: 'UtilitiesApplication',
    operatingSystem: 'Windows 10, Windows 11',
    processorRequirements: 'x64',
    inLanguage: t.lang,
    isAccessibleForFree: true,
    license: gpl3License,
    softwareVersion: latestRelease?.version,
    url: origin ? `${origin}${home}` : desktopRepo,
    downloadUrl: origin ? `${origin}${home}download/` : `${desktopRepo}/releases`,
    image: origin ? `${origin}/brand/share.png` : undefined,
    screenshot: origin ? `${origin}/brand/share.png` : undefined,
    sameAs: [desktopRepo],
    author: { '@id': `${communityGithub}#organization` },
    offers: {
      '@type': 'Offer',
      price: '0',
      priceCurrency: 'USD',
    },
    featureList: Object.values(t.sections).map(([label, heading]) => `${label}: ${heading}`),
  });
}

function makeMobileApp(language, origin, t, m) {
  const home = hrefs[language];
  const latestRelease = mobileHistory.find(item => item.version);
  return compact({
    '@type': 'SoftwareApplication',
    '@id': `${mobileRepo}#software`,
    name: 'Flowstrap Mobile',
    description: t.mobileDescription,
    applicationCategory: 'UtilitiesApplication',
    operatingSystem: 'Android 7.0+',
    inLanguage: t.lang,
    isAccessibleForFree: true,
    license: gpl3License,
    softwareVersion: latestRelease?.version,
    url: origin ? `${origin}${home}mobile/` : mobileRepo,
    downloadUrl: origin ? `${origin}${home}mobile/download/` : `${mobileRepo}/releases`,
    image: origin ? `${origin}/brand/share.png` : undefined,
    screenshot: origin ? `${origin}/brand/share.png` : undefined,
    sameAs: [mobileRepo],
    author: { '@id': `${communityGithub}#organization` },
    offers: {
      '@type': 'Offer',
      price: '0',
      priceCurrency: 'USD',
    },
    featureList: Object.values(m.sections).map(([label, heading]) => `${label}: ${heading}`),
  });
}

function makeFaqNode(questions, t) {
  return {
    '@type': 'FAQPage',
    mainEntity: questions.map(([question, answer]) => ({
      '@type': 'Question',
      name: question,
      acceptedAnswer: {
        '@type': 'Answer',
        text: plainInlineText(answer, t),
      },
    })),
  };
}

export function buildStructuredData(language, page, origin, { title, description, url }) {
  const t = language === 'zh' ? zh : en;
  const m = mobileCopy[language];
  const base = normalizeOrigin(origin);
  const home = hrefs[language];
  const graph = [makeAuthorNode()];

  if (page === 'home') {
    graph.push(compact({
      '@type': 'WebSite',
      '@id': base ? `${base}/#website` : undefined,
      name: 'Flowstrap',
      alternateName: 'Flowstrap Roblox Launcher',
      url: base ? `${base}${home}` : undefined,
      inLanguage: ['zh-CN', 'en'],
      description: t.description,
      publisher: { '@id': `${communityGithub}#organization` },
    }));
    graph.push(makeDesktopApp(language, base, t));
    graph.push(makeFaqNode(t.questions, t));
  } else {
    graph.push(compact({
      '@type': 'WebPage',
      name: title,
      description,
      url: base ? url : undefined,
      inLanguage: t.lang,
      isPartOf: base ? { '@id': `${base}/#website` } : undefined,
    }));
    if (page === 'download') {
      graph.push(makeDesktopApp(language, base, t));
    } else if (page === 'mobile' || page === 'mobile/download') {
      graph.push(makeMobileApp(language, base, t, m));
    } else if (page === 'mobile/guide') {
      graph.push(makeFaqNode(m.questions, t));
    }
    const breadcrumbs = makeBreadcrumbs(language, page, base, t);
    if (breadcrumbs) graph.push(breadcrumbs);
  }

  return {
    '@context': 'https://schema.org',
    '@graph': graph,
  };
}

export function serializeJsonLd(data) {
  return JSON.stringify(data)
    .replaceAll('<', '\\u003c')
    .replaceAll('>', '\\u003e')
    .replaceAll('&', '\\u0026')
    .replaceAll('\u2028', '\\u2028')
    .replaceAll('\u2029', '\\u2029');
}
