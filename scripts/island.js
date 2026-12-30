import './i18n.js';
import "./release-guard.js";
import '@m3e/web/theme';
import './monet.js';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createFlowstrapIsland } from './flowstrap-island.js';
import { applyOverlayTheme } from './overlay-controls.js';

// Rust owns the FIFO. One acknowledgement per actual event, after the final
// exit frame. No demo cycle, fabricated names, shortcut or implicit first toast.
async function init() {
  const theme = document.getElementById('appTheme');
  const island = createFlowstrapIsland(document.getElementById('island'));
  const signal = signal => invoke('island_signal', { signal });
  await listen('flowstrap:overlay-theme', ({ payload }) => applyOverlayTheme(payload));
  await listen('flowstrap:island', async ({ payload }) => {
    try {
      await applyOverlayTheme(payload.theme);
      await island.show(payload.notice, payload.fromBottom);
    } finally {
      await signal('done');
    }
  });
  await theme.updateComplete;
  await signal('ready');
}
if (window.__TAURI_INTERNALS__) void init().catch(console.error);
