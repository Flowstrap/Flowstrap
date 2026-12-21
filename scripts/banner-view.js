import '../styles/release-banner.css';
import { Hct } from '@material/material-color-utilities';
import { bannerPalette, detectChannelFromVersion, renderBannerSvg } from './release-banner.js';

// Only the desktop shell supplies theme colours. Neither network responses
// nor saved settings supply SVG markup, image paths or a custom template.
export function mountBanner(container, options, theme) {
  const channel = options.channel ?? detectChannelFromVersion(options.version || options.toVersion);
  const palette = bannerPalette(Hct, channel, theme);
  container.innerHTML = renderBannerSvg({ ...options, channel, palette });
}
