import '@m3e/web/theme';
import '@m3e/web/shape';
import '@m3e/web/core';
import { seeds } from '../seeds.js';
import { checkRelease } from './release.js';
import { checkMobileRelease } from './mobile-release.js';

const $ = selector => document.querySelector(selector);
const preview = $('#preview-theme');
const motion = matchMedia('(prefers-reduced-motion: reduce)');
const dark = matchMedia('(prefers-color-scheme: dark)');
const root = document.documentElement;
const schemeKey = 'flowstrap:scheme';
const seedKey = 'flowstrap:seed';

function remember(key, value) {
  try {
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  } catch { /* Storage restrictions should not disable the current page. */ }
}

// One validated pair drives the site, M3E preview, icon and theme-specific
// screenshots. Neither changing languages nor a system-theme event resets it.
function applyTheme(seed, preference) {
  seed = seeds.includes(seed) ? seed : seeds[0];
  if (preference === 'light' || preference === 'dark') root.dataset.scheme = preference;
  else delete root.dataset.scheme;
  const mode = root.dataset.scheme || (dark.matches ? 'dark' : 'light');
  root.dataset.seed = seed;
  root.dataset.mode = mode;
  root.style.setProperty('--seed', seed);
  $('meta[name="color-scheme"]').content = root.dataset.scheme || 'light dark';
  const favicon = $('#site-icon');
  const path = '/screenshots/' + seed.slice(1).toLowerCase() + '-' + mode + '/icon.svg';
  if (favicon.getAttribute('href') !== path) favicon.href = path;
  if (preview) {
    preview.setAttribute('scheme', mode);
    preview.setAttribute('color', seed);
    for (const radio of document.querySelectorAll('input[name=seed]')) radio.checked = radio.value === seed;
  }
}
applyTheme(root.dataset.seed, root.dataset.scheme);
dark.addEventListener('change', () => applyTheme(root.dataset.seed, root.dataset.scheme));
window.addEventListener('storage', e => {
  if (!e.key) applyTheme(null, null);
  else if (e.key === schemeKey) applyTheme(root.dataset.seed, e.newValue);
  else if (e.key === seedKey) applyTheme(e.newValue, root.dataset.scheme);
});
const toggle = $('.theme-toggle');
toggle.hidden = false;
toggle.addEventListener('click', () => {
  const next = root.dataset.mode === 'dark' ? 'light' : 'dark';
  const preference = next === (dark.matches ? 'dark' : 'light') ? null : next;
  applyTheme(root.dataset.seed, preference);
  remember(schemeKey, preference);
});

// Use the same semantic link list for the inline and popover navigation.
const menu = $('#navigation');
const trigger = $('.menu-trigger');
const row = $('.nav-wrap');
const nativePopover = 'popover' in HTMLElement.prototype;
let lastWidth = 0;
function measureNavigation() {
  const width = row.clientWidth;
  if (width < lastWidth && row.classList.contains('compact-nav')) {
    lastWidth = width;
    return;
  }
  lastWidth = width;
  const open = nativePopover && menu.matches(':popover-open');
  row.classList.remove('compact-nav');
  menu.removeAttribute('popover');
  menu.hidden = false;
  if (row.scrollWidth > width) {
    row.classList.add('compact-nav');
    if (nativePopover) {
      menu.setAttribute('popover', 'auto');
      if (open) menu.showPopover();
    } else {
      menu.hidden = true;
      trigger.setAttribute('aria-expanded','false');
    }
  }
}
measureNavigation();
const navSize = new ResizeObserver(measureNavigation);
navSize.observe(row);
navSize.observe($('.identity'));
document.fonts.ready.then(measureNavigation);
if (!nativePopover) {
  trigger.addEventListener('click', () => {
    menu.hidden = !menu.hidden;
    trigger.setAttribute('aria-expanded', String(!menu.hidden));
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && row.classList.contains('compact-nav') && !menu.hidden) {
      trigger.click(); trigger.focus();
    }
  });
  document.addEventListener('click', event => {
    if (row.classList.contains('compact-nav') && !menu.hidden && !event.target.closest('nav')) trigger.click();
  });
}
menu.addEventListener('click', event => {
  if (!event.target.closest('a') || !row.classList.contains('compact-nav')) return;
  if (nativePopover) menu.hidePopover();
  else trigger.click();
});
function syncHash() {
  if (document.body.dataset.page === 'mobile') {
    const target = location.hash === '#mobile-download' ? 'download' :
      ['#permissions', '#mobile-faq'].includes(location.hash) ? 'guide' : '';
    if (target) {
      location.replace(location.pathname.replace(/\/?$/, '/') + target + '/' + location.search + location.hash);
      return;
    }
  }
  const language = $('#language');
  language.hash = location.hash;
  for (const a of document.querySelectorAll('#navigation a, .log-index a[href^="#"]')) {
    if (!a.hash || a.origin !== location.origin || a.pathname !== location.pathname) continue;
    if (a.hash === location.hash) a.setAttribute('aria-current','location');
    else a.removeAttribute('aria-current');
  }
}
syncHash();
window.addEventListener('hashchange',syncHash);

if (preview) {
  const swatches = $('.colors');
  swatches.hidden = false;
  swatches.addEventListener('change', e => {
    const input = e.target;
    if (!input.checked) return;
    applyTheme(input.value, root.dataset.scheme);
    remember(seedKey, input.value === seeds[0] ? null : input.value);
    if (!motion.matches) {
      $('.compact .logo')?.animate([{transform:'rotate(-16deg) scale(.83)'},{transform:'rotate(4deg) scale(1.08)',offset:.6},{transform:'none'}],{duration:380,easing:'ease-out'});
    }
  });
  const segments = $('.segments:not([data-friend-mode])');
  if (segments) {
    segments.hidden = false;
    segments.addEventListener('click', e => {
      const button = e.target.closest('button');
      if (!button) return;
      for (const other of segments.querySelectorAll('button')) other.setAttribute('aria-pressed',String(button === other));
      for (const frame of document.querySelectorAll('[data-window]')) frame.hidden = frame.dataset.window !== button.dataset.style;
    });
  }
  const deviceTabs = $('[data-device-tabs]');
  if (deviceTabs) {
    const tabs = [...deviceTabs.querySelectorAll('[role="tab"]')];
    const panels = [...document.querySelectorAll('[data-panel]')];
    const selectDevice = (selected, moveFocus = false) => {
      for (const tab of tabs) {
        const active = tab === selected;
        tab.setAttribute('aria-selected', String(active));
        tab.tabIndex = active ? 0 : -1;
      }
      for (const item of panels) {
        item.hidden = item.dataset.panel === selected.dataset.device ? false : 'until-found';
      }
      if (moveFocus) selected.focus();
    };
    deviceTabs.addEventListener('click', e => {
      const tab = e.target.closest('[role="tab"]');
      if (tab) selectDevice(tab);
    });
    deviceTabs.addEventListener('keydown', e => {
      const idx = tabs.indexOf(e.target.closest('[role="tab"]'));
      if (idx < 0) return;
      let next = null;
      if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
      else if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
      else if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = tabs.length - 1;
      if (next !== null) {
        e.preventDefault();
        selectDevice(tabs[next], true);
      }
    });
    for (const item of panels) {
      item.addEventListener('beforematch', () => {
        const tab = tabs.find(t => t.dataset.device === item.dataset.panel);
        if (tab) selectDevice(tab);
      });
    }
  }
  const demo = $('.demo:not([data-mobile-demo])');
  if (demo) {
    demo.hidden = false;
    demo.addEventListener('click',()=>{
      const island = $('.island');
      island.getAnimations().forEach(a=>a.cancel());
      if (motion.matches) island.animate([{opacity:.42},{opacity:1}],{duration:230});
      else island.animate([
        {transform:'translateY(-140%) scale(.76)',clipPath:'inset(0 40% round 32px)'},
        {transform:'translateY(5%) scale(1.02)',clipPath:'inset(0 38% round 32px)',offset:.35},
        {transform:'translateY(0) scale(1)',clipPath:'inset(0 0 round 32px)'},
      ],{duration:650,easing:'cubic-bezier(.22,.75,.27,1)'});
    });
  }
  const mobileDemo = $('[data-mobile-demo]');
  if (mobileDemo) {
    mobileDemo.hidden = false;
    mobileDemo.addEventListener('click', () => {
      const island = $('.mobile-island');
      island.getAnimations().forEach(a => a.cancel());
      if (motion.matches) island.animate([{opacity:.42},{opacity:1}],{duration:230});
      else island.animate([
        {transform:'translateY(-150%) scale(.78)',clipPath:'inset(0 38% round 32px)'},
        {transform:'translateY(6%) scale(1.02)',clipPath:'inset(0 32% round 32px)',offset:.38},
        {transform:'translateY(0) scale(1)',clipPath:'inset(0 0 round 32px)'},
      ],{duration:640,easing:'cubic-bezier(.22,.75,.27,1)'});
    });
  }
  const friendModes = $('[data-friend-mode]');
  if (friendModes) {
    const friendShell = $('.m-friend-shell');
    const friendShape = $('[data-friend-shape]');
    friendModes.addEventListener('click', e => {
      const button = e.target.closest('button');
      if (!button) return;
      const mode = button.dataset.modeChoice;
      for (const other of friendModes.querySelectorAll('button')) {
        other.setAttribute('aria-pressed', String(button === other));
      }
      for (const card of document.querySelectorAll('[data-friend-state]')) {
        card.hidden = card.dataset.friendState !== mode;
      }
      friendShell?.classList.toggle('is-auto', mode === 'auto');
      friendShape?.setAttribute('name', mode === 'auto' ? 'sunny' : '8-leaf-clover');
    });
  }
  if ('IntersectionObserver' in window && !motion.matches) {
    const reveals = new IntersectionObserver(entries=>{
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        reveals.unobserve(entry.target);
        if (!motion.matches) entry.target.classList.add('revealed');
      }
    },{threshold:.1});
    for (const art of document.querySelectorAll('.feature .art')) reveals.observe(art);
  }
}

for (const control of document.querySelectorAll('.button, .tool, .segments button, .device-tabs [role="tab"]')) {
  const ripple = document.createElement('m3e-ripple');
  ripple.ariaHidden = 'true';
  control.append(ripple);
  ripple.attach(control);
  ripple.disabled = motion.matches;
}
motion.addEventListener('change',()=>{
  for (const ripple of document.querySelectorAll('m3e-ripple')) ripple.disabled = motion.matches;
});
if ($('#mobile-release-panel')) checkMobileRelease();
else if (!document.body.dataset.page.startsWith('mobile')) checkRelease();

if ($('#supporters')) import('./supporters.js');
