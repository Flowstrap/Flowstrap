// Regenerate committed web subsets when new characters are added to the copy.
import { readFile,writeFile } from 'node:fs/promises';
import subset from 'subset-font';

const files = ['locales/zh','locales/en','locales/mobile','locales/changelog','components/page','components/preview','components/mobile','components/changelog','components/about','scripts/supporters'];
const copy = (await Promise.all(files.map(s=>readFile(`src/${s}.js`, 'utf8')))).join('');
const latin = Array.from({length:224},(_,i)=>String.fromCharCode(i+32)).join('')+'…·—–“”€‘’→';
const chinese = [...new Set(copy.replace(/[\x00-\xff]/g,''))].join('')+'年月日';
for (const name of ['inter','notosanssc','jetbrainsmono']) {
  const font = await readFile(`../public/fonts/${name}.ttf`);
  const data = await subset(font, name==='notosanssc' ? chinese : latin, {targetFormat:'woff2',noHinting:true});
  await writeFile(`public/fonts/${name}.woff2`, data);
}
