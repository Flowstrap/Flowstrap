import {
  INDEXNOW_ENDPOINT,
  INDEXNOW_KEY,
  buildIndexNowPayload,
  normalizeOrigin,
} from '../src/seo.js';

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const strict = args.includes('--strict');
const positional = args.find(arg => !arg.startsWith('--'));
const origin = normalizeOrigin(positional || process.env.SITE_URL || '');
const key = (process.env.INDEXNOW_KEY || INDEXNOW_KEY).trim();

if (!origin) {
  const msg = 'SITE_URL is not set; skipping IndexNow submission.';
  if (strict) {
    console.error(msg);
    process.exit(1);
  }
  console.log(msg);
  process.exit(0);
}

const payload = buildIndexNowPayload(origin, key);
if (!payload || payload.urlList.length === 0) {
  console.error('Failed to build IndexNow payload.');
  process.exit(1);
}

if (dryRun) {
  console.log(JSON.stringify(payload, null, 2));
  process.exit(0);
}

async function verifyKeyFile(url, expectedKey, attempts = 3) {
  for (let i = 1; i <= attempts; i++) {
    try {
      const response = await fetch(url, {
        headers: { 'User-Agent': 'Flowstrap-IndexNow/1.0' },
        signal: AbortSignal.timeout(10000),
      });
      if (response.ok) {
        const body = (await response.text()).trim();
        if (body === expectedKey) return true;
        console.warn(`IndexNow key file mismatch at ${url} (attempt ${i}/${attempts}).`);
      } else {
        console.warn(`IndexNow key file returned HTTP ${response.status} at ${url} (attempt ${i}/${attempts}).`);
      }
    } catch (error) {
      console.warn(`Failed to reach ${url} (attempt ${i}/${attempts}): ${error.message}`);
    }
    if (i < attempts) {
      await new Promise(resolve => setTimeout(resolve, 4000));
    }
  }
  return false;
}

const verified = await verifyKeyFile(payload.keyLocation, payload.key);
if (!verified) {
  console.error(`Key verification file not live at ${payload.keyLocation}; aborting IndexNow submission.`);
  process.exit(1);
}

const response = await fetch(INDEXNOW_ENDPOINT, {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json; charset=utf-8',
    'User-Agent': 'Flowstrap-IndexNow/1.0',
  },
  body: JSON.stringify(payload),
  signal: AbortSignal.timeout(15000),
});

if (response.status === 200 || response.status === 202) {
  console.log(`IndexNow accepted ${payload.urlList.length} URLs for ${payload.host} (HTTP ${response.status}).`);
  process.exit(0);
}

const detail = await response.text().catch(() => '');
console.error(`IndexNow submission failed with HTTP ${response.status}: ${detail}`);
process.exit(1);
