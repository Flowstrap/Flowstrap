import "./release-guard.js";
import '@m3e/web/theme';
import '@m3e/web/progress-indicator';
import './monet.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createFlowstrapIsland } from './flowstrap-island.js';

// Rust owns the FIFO. One acknowledgement per actual event, after the final
// exit frame. No demo cycle, fabricated names, shortcut or implicit first toast.
async function init() {
  const theme = document.getElementById('appTheme');
  const island = createFlowstrapIsland(document.getElementById('island'));
  const signal = signal => invoke('island_signal', { signal });
  await listen('flowstrap:island', async ({ payload }) => {
    try {
      const { theme: settings, notice } = payload;
      if (settings?.color) {
        for (const key of ['scheme', 'color', 'variant', 'contrast']) theme.setAttribute(key, settings[key] || 'standard');
        theme.setAttribute('motion', settings.expressiveMotion === false ? 'standard' : 'expressive');
        window.FlowstrapMonet.apply(settings.color, settings.scheme, settings.variant, false);
        await theme.updateComplete;
      }
      await island.show(notice, payload.fromBottom);
    } finally {
      await signal('done');
    }
  });
  await theme.updateComplete;
  await signal('ready');
}
if (window.__TAURI_INTERNALS__) void init().catch(console.error);
