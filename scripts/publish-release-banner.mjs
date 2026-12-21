// Publish only to the release created by this workflow. The installer and
// checksums are uploaded separately and never bundled into the artwork ZIP.
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';

const start = '<!-- flowstrap:update-banner -->';
const end = '<!-- /flowstrap:update-banner -->';

export function withUpdateBanner(notes, repo, tag) {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo) || !/^v\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(tag)) {
    throw new Error('Invalid release owner, repository or tag');
  }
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { TAG, VERSION, GITHUB_REPOSITORY } = process.env;
  if (!VERSION || TAG !== `v${VERSION}`) throw new Error('Unexpected release tag');
  const names = ['light.png', 'dark.png', 'light.svg', 'dark.svg'].map(suffix => `flowstrap-update-${suffix}`);
  const gh = (args, input) => execFileSync('gh', ['release', ...args], { encoding: 'utf8', input });
  gh(['upload', TAG, ...names.map(name => resolve('release-art', name)), '--clobber']);
  const { body, assets } = JSON.parse(gh(['view', TAG, '--json', 'body,assets']));
  if (!names.every(name => assets.some(a => a.name === name && a.size > 0))) throw new Error('Missing banner asset');
  const notes = withUpdateBanner(body ?? '', GITHUB_REPOSITORY, TAG);
  if (notes !== body) gh(['edit', TAG, '--notes-file', '-'], notes);
}
