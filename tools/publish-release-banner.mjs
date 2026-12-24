import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { basename, resolve } from 'node:path';

const start = '<!-- flowstrap:update-banner -->';
const end = '<!-- /flowstrap:update-banner -->';

function validateTarget(repo, tag) {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo) || !/^v\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(tag)) {
    throw new Error('Invalid release owner, repository or tag');
  }
}

export function withUpdateBanner(notes, repo, tag) {
  validateTarget(repo, tag);
  const base = `https://github.com/${repo}/releases/download/${tag}/flowstrap-update`;
  const banner = `${start}
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="${base}-dark.png">
  <img alt="Flowstrap ${tag}" src="${base}-light.png" width="1280">
</picture>
${end}`;
  // Re-running a job must preserve both Release Please and hand-edited notes.
  const index = notes.indexOf(start);
  const stop = notes.indexOf(end);
  if (index < 0 && stop < 0) return `${banner}\n\n${notes}`;
  if (index < 0 || stop < index || index !== notes.lastIndexOf(start) || stop !== notes.lastIndexOf(end)) {
    throw new Error('Invalid release banner markers');
  }
  return notes.slice(0, index) + banner + notes.slice(stop + end.length);
}

// Only a draft produced by this Release Please run may be modified. A retry
// can replace partial uploads, but must never clobber a published installer.
export function publishRelease({ TAG: tag, VERSION: version, GITHUB_REPOSITORY: repo, RELEASE_ID: id }, gh) {
  validateTarget(repo, tag);
  if (tag !== `v${version}` || !/^[1-9]\d*$/.test(id)) throw new Error('Unexpected release target');
  const readDraft = () => {
    const release = JSON.parse(gh(['view', tag, '--json', 'databaseId,tagName,isDraft,body,assets']));
    if (String(release.databaseId) !== id || release.tagName !== tag || !release.isDraft) {
      throw new Error(`Expected Release Please draft ${id} for ${tag}`);
    }
    return release;
  };
  const nsis = 'src-tauri/target/release/bundle/nsis';
  const files = [
    resolve(nsis, `Flowstrap_${version}_x64-setup.exe`),
    resolve(nsis, 'SHA256SUMS.txt'),
    ...['light.png', 'dark.png', 'light.svg', 'dark.svg'].map(suffix => resolve('release-art', `flowstrap-update-${suffix}`)),
  ];
  readDraft();
  gh(['upload', tag, ...files, '--clobber']);
  // Read notes again after uploading so edits made during the build survive.
  const { body, assets } = readDraft();
  for (const file of files) {
    const name = basename(file);
    if (!assets.some(a => a.name === name && a.state === 'uploaded' && a.size > 0)) {
      throw new Error(`Missing or incomplete release asset: ${name}`);
    }
  }
  const notes = withUpdateBanner(body ?? '', repo, tag);
  const prerelease = version.startsWith('0.') || version.includes('-');
  // Update notes and visibility in one request, even on a retry with identical notes.
  gh(['edit', tag, '--notes-file', '-', '--draft=false', `--prerelease=${prerelease}`], notes);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  publishRelease(process.env, (args, input) => execFileSync('gh', [
    'release', ...args, '--repo', process.env.GITHUB_REPOSITORY,
  ], { encoding: 'utf8', input }));
}
