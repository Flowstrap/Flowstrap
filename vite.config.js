import { defineConfig } from 'vite';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

function i18nFilePlugin() {
  const dir = resolve('I18N');
  return {
    name: 'flowstrap-i18n-file',
    configureServer(server) {
      server.middlewares.use('/I18N', (request, response, next) => {
        const name = String(request.url || '').split('?')[0].replace(/^\/+/, '');
        if (!/^[A-Za-z0-9_-]+\.json$/.test(name)) return next();
        const file = resolve(dir, name);
        if (!existsSync(file)) return next();
        try {
          response.statusCode = 200;
          response.setHeader('Content-Type', 'application/json; charset=utf-8');
          response.end(readFileSync(file));
        } catch (error) {
          next(error);
        }
      });
    },
    closeBundle() {
      const output = resolve('dist/I18N');
      mkdirSync(output, { recursive: true });
      for (const file of readdirSync(dir)) {
        if (file.endsWith('.json')) {
          copyFileSync(resolve(dir, file), resolve(output, file));
        }
      }
    }
  };
}

export default defineConfig({
  plugins: [i18nFilePlugin()],
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    sourcemap: false,
    rollupOptions: { input: ['index.html', 'overlay.html', 'island.html', 'chat.html', 'installer/index.html'] },
  },
});
