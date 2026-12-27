import supporters from './api/supporters.js';
import { defineConfig, loadEnv } from 'vite';
import release from './api/release.js';
import mobileRelease from './api/mobile-release.js';
import { renderPage } from './src/components/page.js';
import { buildRobotsTxt, buildSitemapXml, resolveSiteOrigin } from './src/seo.js';

function localMiddleware(origin) {
  return server => {
    server.middlewares.use((req, res, next) => {
      const pathname = req.url.split('?')[0];
      if (pathname === '/api/supporters') return supporters(req, res);
      if (pathname === '/api/release') return release(req, res);
      if (pathname === '/api/mobile-release') return mobileRelease(req, res);
      const fallbackOrigin = req.headers.host ? `http://${req.headers.host}` : '';
      if (pathname === '/robots.txt') {
        res.setHeader('Content-Type', 'text/plain; charset=utf-8');
        res.end(buildRobotsTxt(origin || fallbackOrigin));
        return;
      }
      if (pathname === '/sitemap.xml') {
        res.setHeader('Content-Type', 'application/xml; charset=utf-8');
        res.end(buildSitemapXml(origin || fallbackOrigin));
        return;
      }
      next();
    });
  };
}

export default defineConfig(({ mode }) => {
  const origin = resolveSiteOrigin(loadEnv(mode, process.cwd(), ''));
  return {
    appType: 'mpa',
    plugins: [{
      name: 'flowstrap-pages',
      configureServer: localMiddleware(origin),
      configurePreviewServer: localMiddleware(origin),
      transformIndexHtml: {
        order: 'pre',
        handler(html) {
          const entry = html.match(/<!-- page:(zh|en):(home|about|mobile(?:\/(?:about|guide|download|changelog))?|download|changelog) -->/);
          return entry ? renderPage(entry[1], entry[2], origin) : html;
        },
      },
      generateBundle() {
        this.emitFile({ type: 'asset', fileName: 'robots.txt', source: buildRobotsTxt(origin) });
        if (origin) {
          this.emitFile({ type: 'asset', fileName: 'sitemap.xml', source: buildSitemapXml(origin) });
        }
      },
    }],
    build: {
      target: 'es2022',
      rollupOptions: {
        input: [
          'about/index.html', 'en/about/index.html', 'mobile/about/index.html', 'en/mobile/about/index.html',
          'en/mobile/changelog/index.html',
          'en/mobile/download/index.html',
          'en/mobile/guide/index.html',
          'mobile/changelog/index.html',
          'mobile/download/index.html',
          'mobile/guide/index.html',
          'index.html', 'mobile/index.html', 'download/index.html', 'changelog/index.html',
          'en/index.html', 'en/mobile/index.html', 'en/download/index.html', 'en/changelog/index.html',
        ],
      },
    },
  };
});
