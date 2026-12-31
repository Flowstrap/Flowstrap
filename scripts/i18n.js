export const LOCALE_STORAGE_KEY = 'flowstrap_locale_v1';
export const SUPPORTED_LOCALES = Object.freeze(['zh-CN', 'en']);
const TRANSLATABLE_ATTRS = ['aria-label', 'aria-description', 'placeholder', 'title', 'alt', 'clear-label'];
const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'CODE', 'PRE']);
const PLACEHOLDER_RE = /\{(\d+)\}/g;

const cache = new Map();
const origText = new WeakMap();
const origAttrs = new WeakMap();
const listeners = new Set();

let currentPref = readStoredPref();
let activeLocale = resolveLocale(currentPref);
let activeStrings = {};
let activePatterns = [];
let applying = false;
let applySeq = 0;
let observer = null;
let channel = null;

function readStoredPref() {
  try {
    const raw = globalThis.localStorage?.getItem(LOCALE_STORAGE_KEY);
    if (raw === 'zh-CN' || raw === 'en' || raw === 'system') return raw;
  } catch (_) {}
  return 'system';
}

export function resolveLocale(pref = currentPref) {
  if (pref === 'zh-CN' || pref === 'en') return pref;
  const langs = Array.isArray(navigator.languages) && navigator.languages.length
    ? navigator.languages
    : [navigator.language || 'zh-CN'];
  for (const raw of langs) {
    const tag = String(raw || '').toLowerCase();
    if (tag.startsWith('zh')) return 'zh-CN';
    if (tag.startsWith('en')) return 'en';
  }
  return 'zh-CN';
}

function escapeRegex(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function compilePatterns(patterns = []) {
  const compiled = [];
  for (const entry of patterns) {
    if (!entry || typeof entry.match !== 'string' || typeof entry.replace !== 'string') continue;
    try {
      const tokens = [];
      let cursor = 0;
      let regex = '';
      PLACEHOLDER_RE.lastIndex = 0;
      let m;
      while ((m = PLACEHOLDER_RE.exec(entry.match)) !== null) {
        regex += escapeRegex(entry.match.slice(cursor, m.index));
        const slot = Number(m[1]);
        tokens.push(slot);
        regex += '(.+?)';
        cursor = m.index + m[0].length;
      }
      if (!tokens.length) continue;
      regex += escapeRegex(entry.match.slice(cursor));
      const re = new RegExp(`^${regex}$`, 's');
      compiled.push({
        re,
        replace: entry.replace,
        tokens,
        literalLen: entry.match.replace(PLACEHOLDER_RE, '').length,
      });
    } catch (_) {}
  }
  // Prefer more specific patterns (longer fixed literal text) first.
  compiled.sort((a, b) => b.literalLen - a.literalLen);
  return compiled;
}

async function loadLocalePack(locale) {
  if (cache.has(locale)) return cache.get(locale);
  let data = { locale, strings: {}, patterns: [] };
  try {
    const base = typeof import.meta !== 'undefined' && import.meta.env?.BASE_URL ? import.meta.env.BASE_URL : '/';
    const response = await fetch(`${base}I18N/${locale}.json`, { cache: 'no-store' });
    if (response.ok) {
      const parsed = await response.json();
      data = {
        locale,
        strings: parsed.strings || {},
        patterns: compilePatterns(parsed.patterns || []),
      };
    }
  } catch (error) {
    console.warn(`Unable to load I18N/${locale}.json`, error);
  }
  cache.set(locale, data);
  return data;
}

function lookup(raw) {
  if (!raw || activeLocale === 'zh-CN') return raw;
  const exact = activeStrings[raw];
  if (exact !== undefined) return exact;
  for (const pat of activePatterns) {
    const m = pat.re.exec(raw);
    if (!m) continue;
    const captures = new Map();
    for (let i = 0; i < pat.tokens.length; i++) {
      const val = m[i + 1];
      captures.set(pat.tokens[i], activeStrings[val] ?? val);
    }
    return pat.replace.replace(PLACEHOLDER_RE, (_, slot) => captures.get(Number(slot)) ?? '');
  }
  return raw;
}

function isSkippedElement(node) {
  const el = node instanceof Element ? node : node?.parentElement;
  if (!el) return false;
  return SKIP_TAGS.has(el.tagName);
}

function translateTextNode(node, useStoredSource = false) {
  if (isSkippedElement(node)) return;
  const current = node.nodeValue ?? '';
  const trimmed = current.trim();
  if (!trimmed) return;

  if (!useStoredSource || !origText.has(node)) {
    origText.set(node, current);
  }
  const source = origText.get(node);
  const srcTrimmed = source.trim();
  if (!srcTrimmed) return;

  const translated = activeLocale === 'zh-CN'
    ? (activeStrings[srcTrimmed] ?? srcTrimmed)
    : lookup(srcTrimmed);
  const start = source.indexOf(srcTrimmed);
  const next = source.slice(0, start) + translated + source.slice(start + srcTrimmed.length);
  if (current !== next) {
    node.nodeValue = next;
  }
}

function translateElementAttrs(element, useStoredSource = false) {
  if (!(element instanceof Element) || SKIP_TAGS.has(element.tagName)) return;
  let stored = origAttrs.get(element);
  if (!stored) {
    stored = new Map();
    origAttrs.set(element, stored);
  }
  for (const attr of TRANSLATABLE_ATTRS) {
    if (!element.hasAttribute(attr)) continue;
    const current = element.getAttribute(attr);
    if (!useStoredSource || !stored.has(attr)) {
      stored.set(attr, current);
    }
    const source = stored.get(attr);
    if (!source) continue;
    const next = activeLocale === 'zh-CN'
      ? (activeStrings[source] ?? source)
      : lookup(source);
    if (current !== next) {
      element.setAttribute(attr, next);
    }
  }
}

function translateTree(root, useStoredSource = false) {
  applying = true;
  try {
    if (root instanceof Element) translateElementAttrs(root, useStoredSource);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) translateTextNode(walker.currentNode, useStoredSource);
    if (root instanceof Element) {
      for (const el of root.querySelectorAll('*')) translateElementAttrs(el, useStoredSource);
    }
  } finally {
    // Discard self-caused mutation records synchronously before releasing `applying`,
    // otherwise the MutationObserver microtask overwrites origText/origAttrs with translations.
    observer?.takeRecords();
    applying = false;
  }
}

function refreshSelectControls() {
  applying = true;
  try {
    for (const select of document.querySelectorAll('m3e-select')) {
      try {
        // m3e-option caches its label on slotchange (not characterData), and m3e-select
        // renders that cached option.label in its trigger. Dispatching slotchange on each
        // option's default slot refreshes option.label in place without replacing text nodes.
        for (const option of select.querySelectorAll('m3e-option')) {
          option.shadowRoot?.querySelector('slot:not([name])')?.dispatchEvent(new Event('slotchange'));
        }
        const marker = document.createComment('');
        select.appendChild(marker);
        marker.remove();
        select.requestUpdate?.();
      } catch (_) {}
    }
  } finally {
    observer?.takeRecords();
    applying = false;
  }
}

function applyTitle() {
  applying = true;
  try {
    if (!origText.has(document)) {
      origText.set(document, document.title || '');
    }
    const source = origText.get(document);
    if (!source) return;
    document.title = activeLocale === 'zh-CN' ? (activeStrings[source] ?? source) : lookup(source);
  } finally {
    observer?.takeRecords();
    applying = false;
  }
}

async function applyActiveLocale(pref, { broadcast = false } = {}) {
  const seq = ++applySeq;
  currentPref = pref;
  const targetLocale = resolveLocale(pref);
  const pack = await loadLocalePack(targetLocale);
  if (seq !== applySeq) return;
  activeLocale = targetLocale;
  activeStrings = pack.strings;
  activePatterns = pack.patterns;
  document.documentElement.lang = activeLocale;
  applyTitle();
  translateTree(document.documentElement, true);
  refreshSelectControls();
  if (broadcast) {
    try { channel?.postMessage({ pref }); } catch (_) {}
  }
  for (const fn of listeners) {
    try { fn(activeLocale, currentPref); } catch (_) {}
  }
}

export function getLocalePref() {
  return currentPref;
}

export function getLocale() {
  return activeLocale;
}

export async function setLocale(pref) {
  const normalized = pref === 'zh-CN' || pref === 'en' ? pref : 'system';
  try {
    globalThis.localStorage?.setItem(LOCALE_STORAGE_KEY, normalized);
  } catch (_) {}
  await applyActiveLocale(normalized, { broadcast: true });
}

export function onLocaleChange(callback) {
  if (typeof callback !== 'function') return () => {};
  listeners.add(callback);
  return () => listeners.delete(callback);
}

export function t(value, vars) {
  let out = lookup(String(value ?? ''));
  if (vars && typeof vars === 'object') {
    out = out.replace(/\{(\w+)\}/g, (_, k) => (k in vars ? String(vars[k]) : `{${k}}`));
  }
  return out;
}

function setupObserver() {
  if (observer || typeof MutationObserver === 'undefined') return;
  observer = new MutationObserver(records => {
    if (applying) return;
    applying = true;
    try {
      for (const record of records) {
        if (record.type === 'characterData') {
          origText.set(record.target, record.target.nodeValue ?? '');
          translateTextNode(record.target, false);
        } else if (record.type === 'attributes' && record.target instanceof Element) {
          let stored = origAttrs.get(record.target);
          if (!stored) {
            stored = new Map();
            origAttrs.set(record.target, stored);
          }
          stored.set(record.attributeName, record.target.getAttribute(record.attributeName));
          translateElementAttrs(record.target, false);
        } else {
          for (const node of record.addedNodes) {
            if (node.nodeType === Node.TEXT_NODE) {
              translateTextNode(node, false);
            } else if (node.nodeType === Node.ELEMENT_NODE) {
              if (node instanceof Element) translateElementAttrs(node, false);
              const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
              while (walker.nextNode()) translateTextNode(walker.currentNode, false);
              if (node instanceof Element) {
                for (const el of node.querySelectorAll('*')) translateElementAttrs(el, false);
              }
            }
          }
        }
      }
    } finally {
      observer?.takeRecords();
      applying = false;
    }
  });
  observer.observe(document.documentElement, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: TRANSLATABLE_ATTRS,
  });
}

function setupCrossWindowSync() {
  try {
    channel = new BroadcastChannel('flowstrap_locale');
    channel.addEventListener('message', event => {
      const pref = event.data?.pref;
      if (pref === 'system' || pref === 'zh-CN' || pref === 'en') {
        applyActiveLocale(pref, { broadcast: false });
      }
    });
  } catch (_) {}
  window.addEventListener('storage', event => {
    if (event.key === LOCALE_STORAGE_KEY) {
      const pref = readStoredPref();
      void applyActiveLocale(pref, { broadcast: false });
    }
  });
  window.addEventListener('languagechange', () => {
    if (currentPref === 'system') {
      void applyActiveLocale('system', { broadcast: false });
    }
  });
}

// Initialize immediately on module import
if (typeof document !== 'undefined') {
  const initial = await loadLocalePack(activeLocale);
  activeStrings = initial.strings;
  activePatterns = initial.patterns;
  document.documentElement.lang = activeLocale;
  applyTitle();
  translateTree(document.documentElement, false);
  setupObserver();
  setupCrossWindowSync();
}
