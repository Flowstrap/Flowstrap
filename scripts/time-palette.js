export const TIME_PALETTE_STORAGE_KEY = 'flowstrap_time_palette_v2';
const LEGACY_STORAGE_KEY = 'flowstrap_time_palette_v1';

export const TIME_PERIODS = Object.freeze([
  {
    id: 'deep-night', name: '夜深', range: '00:00–04:59', start: 0, end: 5, shape: 'gem',
    colors: [
      ['深海蓝', '#365E80'], ['雾紫', '#705B8F'], ['湖底青', '#386E70'],
      ['石板蓝', '#536A8C'], ['莓果灰', '#80586B'],
    ],
  },
  {
    id: 'first-light', name: '破晓', range: '05:00–08:59', start: 5, end: 9, shape: 'arch',
    colors: [
      ['晨雾蓝', '#587A98'], ['杏花粉', '#B56B78'], ['霞光橙', '#A96743'],
      ['薄暮紫', '#79699A'], ['雾松绿', '#587C78'],
    ],
  },
  {
    id: 'morning', name: '上午', range: '09:00–11:59', start: 9, end: 12, shape: 'flower',
    colors: [
      ['晴空蓝', '#397999'], ['新叶绿', '#548053'], ['浅紫藤', '#78699C'],
      ['麦穗金', '#957344'], ['石青', '#477A7A'],
    ],
  },
  {
    id: 'daylight', name: '日中', range: '12:00–15:59', start: 12, end: 16, shape: 'circle',
    colors: [
      ['晴海青', '#177C89'], ['远山蓝', '#506FA5'], ['叶脉绿', '#5F7D48'],
      ['山茶红', '#B65F59'], ['夏日紫', '#725FAC'],
    ],
  },
  {
    id: 'late-day', name: '暮色', range: '16:00–19:59', start: 16, end: 20, shape: 'sunny',
    colors: [
      ['夕照橘', '#B66D46'], ['石榴红', '#A65C68'], ['鸢尾紫', '#80659F'],
      ['苔原绿', '#68784E'], ['陶土棕', '#9B6B51'],
    ],
  },
  {
    id: 'evening', name: '入夜', range: '20:00–23:59', start: 20, end: 24, shape: 'puffy-diamond',
    colors: [
      ['星夜蓝', '#485D8A'], ['松针绿', '#4D7165'], ['夜幕紫', '#745F91'],
      ['酒红', '#9E5867'], ['雨夜青', '#477783'],
    ],
  },
]);

const byId = new Map(TIME_PERIODS.map(period => [period.id, period]));
const validSeed = /^#[\da-f]{6}$/i;
const memorySeeds = new Map();

export function timePeriodAt(date = new Date()) {
  const hour = date instanceof Date ? date.getHours() : NaN;
  return TIME_PERIODS.find(period => hour >= period.start && hour < period.end) ?? TIME_PERIODS[0];
}

function normalizeSeed(value, expectedPeriod) {
  const period = byId.get(expectedPeriod || value?.period);
  if (!period || value?.period !== period.id || !validSeed.test(String(value?.hex || ''))) return null;
  const match = period.colors.find(([, hex]) => hex.toLowerCase() === String(value.hex).toLowerCase());
  return match ? { period: period.id, name: match[0], hex: match[1] } : null;
}

export function chooseTimeColor(periodOrId, { previousColor, random = Math.random } = {}) {
  const period = typeof periodOrId === 'string' ? byId.get(periodOrId) : periodOrId;
  if (!period?.colors?.length) throw new RangeError('未知的时段配色');
  const choices = period.colors.filter(([, hex]) => hex.toLowerCase() !== String(previousColor || '').toLowerCase());
  const pool = choices.length ? choices : period.colors;
  const sample = Number(random());
  const index = Number.isFinite(sample) ? Math.min(pool.length - 1, Math.max(0, Math.floor(sample * pool.length))) : 0;
  const [name, hex] = pool[index];
  return { period: period.id, name, hex };
}

function getStorage(storage) {
  if (storage !== undefined) return storage;
  try { return globalThis.localStorage; } catch (_) { return undefined; }
}

function writePalette(storage, colors) {
  if (!storage?.setItem) return false;
  try {
    storage.setItem(TIME_PALETTE_STORAGE_KEY, JSON.stringify({ version: 2, colors }));
    try { storage.removeItem(LEGACY_STORAGE_KEY); } catch (_) {}
    return true;
  } catch (_) { return false; }
}

function readPalette(storage) {
  const target = getStorage(storage);
  const empty = { target, colors: {} };
  if (!target?.getItem) return empty;

  try {
    const parsed = JSON.parse(target.getItem(TIME_PALETTE_STORAGE_KEY) || 'null');
    if (parsed?.version === 2 && parsed.colors && typeof parsed.colors === 'object') {
      const colors = {};
      for (const period of TIME_PERIODS) {
        const seed = normalizeSeed({ ...parsed.colors[period.id], period: period.id }, period.id);
        if (seed) colors[period.id] = seed;
      }
      return { target, colors };
    }
  } catch (_) {}

  try {
    const legacy = JSON.parse(target.getItem(LEGACY_STORAGE_KEY) || 'null');
    const seed = normalizeSeed(legacy);
    if (seed) {
      const colors = { [seed.period]: seed };
      writePalette(target, colors);
      return { target, colors };
    }
  } catch (_) {}
  return empty;
}

export function getTimeColor(date = new Date(), storage) {
  const period = timePeriodAt(date);
  const stored = readPalette(storage).colors[period.id];
  if (stored) {
    memorySeeds.set(period.id, stored);
    return stored;
  }
  if (memorySeeds.has(period.id)) return memorySeeds.get(period.id);
  const next = chooseTimeColor(period);
  saveTimeColor(next, storage);
  return next;
}

export function shuffleTimeColor(date = new Date(), storage, random = Math.random) {
  const period = timePeriodAt(date);
  const previous = getTimeColor(date, storage);
  const next = chooseTimeColor(period, { previousColor: previous.hex, random });
  saveTimeColor(next, storage);
  return next;
}

export function saveTimeColor(value, storage) {
  const seed = normalizeSeed(value);
  if (!seed) return false;
  memorySeeds.set(seed.period, seed);
  const { target, colors } = readPalette(storage);
  colors[seed.period] = seed;
  return writePalette(target, colors);
}

export function clearTimeColor(storage) {
  memorySeeds.clear();
  const target = getStorage(storage);
  try { target?.removeItem(TIME_PALETTE_STORAGE_KEY); } catch (_) {}
  try { target?.removeItem(LEGACY_STORAGE_KEY); } catch (_) {}
}

export function localClock(date = new Date()) {
  return new Intl.DateTimeFormat('zh-CN', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(date);
}