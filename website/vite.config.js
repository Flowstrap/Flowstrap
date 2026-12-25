import { defineConfig, loadEnv } from 'vite';
import release from './api/release.js';
import mobileRelease from './api/mobile-release.js';
import { renderPage } from './src/components/page.js';

function localRelease(server) {
  server.middlewares.use((req, res, next) => {
    const pathname = req.url.split('?')[0];
    if (pathname === '/api/release') return release(req, res);
    if (pathname === '/api/mobile-release') return mobileRelease(req, res);
    next();
  });
}

export default defineConfig(({ mode }) => {
  const { SITE_URL, VERCEL_PROJECT_PRODUCTION_URL } = loadEnv(mode, process.cwd(), '');
  const origin = SITE_URL || (VERCEL_PROJECT_PRODUCTION_URL && `https://${VERCEL_PROJECT_PRODUCTION_URL}`);
  return {
    appType: 'mpa',
    plugins: [{
      name: 'flowstrap-pages',
      configureServer: localRelease,
      configurePreviewServer: localRelease,
      transformIndexHtml: {
        order: 'pre',
        handler(html) {
          const entry = html.match(/<!-- page:(zh|en):(home|mobile(?:\/(?:guide|download|changelog))?|download|changelog) -->/);
          return entry ? renderPage(entry[1], entry[2], origin ? new URL(origin).origin : '') : html;
        },
      },
    }],
    build: {
      target: 'es2022',
      rollupOptions: {
        input: [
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
