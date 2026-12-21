import assert from 'node:assert/strict';
import test from 'node:test';
import {
  TIME_PALETTE_STORAGE_KEY, TIME_PERIODS, chooseTimeColor, clearTimeColor,
  getTimeColor, localClock, saveTimeColor, shuffleTimeColor, timePeriodAt,
} from '../scripts/time-palette.js';

const LEGACY_STORAGE_KEY = 'flowstrap_time_palette_v1';

class MemoryStorage {
  values = new Map();
  getItem(key) { return this.values.get(key) ?? null; }
  setItem(key, value) { this.values.set(key, String(value)); }
  removeItem(key) { this.values.delete(key); }
}

const localDate = (hour, minute = 30) => new Date(2026, 0, 15, hour, minute);

test('local hours select six consecutive, unambiguous periods including both boundaries', () => {
  assert.equal(TIME_PERIODS.length, 6);
  assert.equal(timePeriodAt(localDate(0)).id, 'deep-night');
  assert.equal(timePeriodAt(localDate(4, 59)).id, 'deep-night');
  assert.equal(timePeriodAt(localDate(5)).id, 'first-light');
  assert.equal(timePeriodAt(localDate(8, 59)).id, 'first-light');
  assert.equal(timePeriodAt(localDate(9)).id, 'morning');
  assert.equal(timePeriodAt(localDate(12)).id, 'daylight');
  assert.equal(timePeriodAt(localDate(16)).id, 'late-day');
  assert.equal(timePeriodAt(localDate(20)).id, 'evening');
  assert.equal(timePeriodAt(localDate(23, 59)).id, 'evening');
});

test('every period offers only explicit in-gamut sRGB seed swatches', () => {
  for (const period of TIME_PERIODS) {
    assert.ok(period.colors.length >= 5);
    for (const [name, hex] of period.colors) {
      assert.ok(name.trim());
      assert.match(hex, /^#[\da-f]{6}$/i);
    }
  }
});

test('each period keeps its own seed across periods and a simulated app restart', () => {
  const storage = new MemoryStorage();
  const morning = getTimeColor(localDate(10), storage);
  const daylight = getTimeColor(localDate(13), storage);
  assert.deepEqual(getTimeColor(localDate(11, 59), storage), morning);
  assert.deepEqual(getTimeColor(localDate(14), storage), daylight);
  assert.deepEqual(JSON.parse(storage.getItem(TIME_PALETTE_STORAGE_KEY)), {
    version: 2,
    colors: { morning, daylight },
  });

  const persisted = storage.getItem(TIME_PALETTE_STORAGE_KEY);
  clearTimeColor(new MemoryStorage()); // Clear the module's in-memory fallback, not persisted data.
  const reopened = new MemoryStorage();
  reopened.setItem(TIME_PALETTE_STORAGE_KEY, persisted);
  assert.deepEqual(getTimeColor(localDate(10), reopened), morning);
  assert.deepEqual(getTimeColor(localDate(13), reopened), daylight);
});

test('the previous single-period cache is migrated without accepting a mismatched color', () => {
  const storage = new MemoryStorage();
  const morning = chooseTimeColor(timePeriodAt(localDate(10)), { random: () => 0.4 });
  storage.setItem(LEGACY_STORAGE_KEY, JSON.stringify(morning));
  clearTimeColor(new MemoryStorage());
  assert.deepEqual(getTimeColor(localDate(10), storage), morning);
  const migrated = JSON.parse(storage.getItem(TIME_PALETTE_STORAGE_KEY));
  assert.deepEqual(migrated.colors.morning, morning);
  assert.equal(storage.getItem(LEGACY_STORAGE_KEY), null);
  const daylight = getTimeColor(localDate(13), storage);
  assert.equal(daylight.period, 'daylight');
  assert.deepEqual(getTimeColor(localDate(10), storage), morning);
  assert.deepEqual(JSON.parse(storage.getItem(TIME_PALETTE_STORAGE_KEY)).colors, { morning, daylight });

  const mismatched = new MemoryStorage();
  mismatched.setItem(TIME_PALETTE_STORAGE_KEY, JSON.stringify({
    version: 2,
    colors: { morning: { period: 'morning', name: 'wrong', hex: '#177C89' } },
  }));
  clearTimeColor(new MemoryStorage());
  const corrected = getTimeColor(localDate(10), mismatched);
  assert.ok(TIME_PERIODS.find(period => period.id === 'morning').colors.some(([, hex]) => hex === corrected.hex));
  assert.notEqual(corrected.hex, '#177C89');
});

test('shuffle selects a different seed in the same period on every immediate reroll', () => {
  const storage = new MemoryStorage();
  const date = localDate(10);
  const first = chooseTimeColor(timePeriodAt(date), { random: () => 0 });
  assert.equal(saveTimeColor(first, storage), true);
  const second = shuffleTimeColor(date, storage, () => 0);
  const third = shuffleTimeColor(date, storage, () => 0);
  assert.equal(second.period, first.period);
  assert.notEqual(second.hex, first.hex);
  assert.notEqual(third.hex, second.hex);
});

test('clearing removes both current and legacy caches and permits a new sample', () => {
  const storage = new MemoryStorage();
  getTimeColor(localDate(17), storage);
  storage.setItem(LEGACY_STORAGE_KEY, '{}');
  clearTimeColor(storage);
  assert.equal(storage.getItem(TIME_PALETTE_STORAGE_KEY), null);
  assert.equal(storage.getItem(LEGACY_STORAGE_KEY), null);
  assert.equal(getTimeColor(localDate(17), storage).period, 'late-day');
});

test('local wall clock follows the supplied date and 24-hour formatting', () => {
  assert.match(localClock(localDate(5, 7)), /05:07/);
  assert.match(localClock(localDate(23, 59)), /23:59/);
});