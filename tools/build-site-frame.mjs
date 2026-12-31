import { readFile, writeFile } from 'node:fs/promises';
import { header, footer, scheme } from './site-frame.mjs';

for (const [name,key] of [['index','home'],['downloads','downloads'],['platforms','downloads']]) {
  const file = new URL('../site/' + name + '.html', import.meta.url);
  const src = await readFile(file, 'utf8');
  const page = src
    .replace(/<!--MORI_SCHEME-->|<script data-initial-scheme>[\s\S]*?<\/script>/, () => scheme.replace('<script>', '<script data-initial-scheme>'))
    .replace(/<!--MORI_HEADER-->|<header class="site-header">[\s\S]*?<\/header>/, () => header(key))
    .replace(/<!--MORI_FOOTER-->|<footer class="site-footer">[\s\S]*?<\/footer>/, () => footer());
  if (!page.includes('class="site-header"') || !page.includes('class="site-footer"')) throw Error(name + ' 缺少页面导航');
  if (page !== src) await writeFile(file, page);
}
