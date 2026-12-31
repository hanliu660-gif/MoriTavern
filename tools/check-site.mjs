#!/usr/bin/env node
// 仅检查站内文件和锚点，不发送网络请求。在 /mori/ 下模拟部署，防止根路径误用。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { join, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { header, footer } from './site-frame.mjs';

const root = fileURLToPath(new URL('../site/', import.meta.url));
const base = 'https://example.invalid/mori/';
const read = path => readFileSync(join(root, path), 'utf8');
const paths = readdirSync(root, { recursive: true })
  .filter(f => statSync(join(root, f)).isFile())
  .map(f => f.split(sep).join('/'));
const docs = JSON.parse(read('docs/search-index.json'));
const ids = new Map();
const links = [];
const link = (file, href) => links.push([file, href]);
for (const file of paths) {
  if (file.endsWith('.css')) {
    for (const [, url] of read(file).matchAll(/url\(['"]?([^)'"]+)/g)) if (!url.startsWith('data:')) link(file, url);
    continue;
  }
  if (file.endsWith('.md')) {
    for (const [, url] of read(file).matchAll(/\]\(([^)]+)\)/g)) link(file, url);
    continue;
  }
  if (!file.endsWith('.html')) continue;
  const src = read(file).replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '');
  const found = [...src.matchAll(/\sid="([^"]+)"/g)].map(m => m[1]);
  ids.set(file, new Set(found));
  assert.equal(found.length, ids.get(file).size, '重复 id ' + file);
  for (const [, url] of src.matchAll(/\s(?:href|src)="([^"]+)"/g)) link(file, url);
  if (src.includes('http-equiv="refresh"')) continue;
  const doc = file.startsWith('docs/');
  const key = doc ? (file === 'docs/changelog.html' ? 'changelog' : 'docs') :
    file === 'index.html' ? 'home' : 'downloads';
  const prefix = doc ? '../' : './';
  assert.ok(src.includes(header(key, prefix)) && src.includes(footer(prefix)), '请重新生成导航 ' + file);
}
for (const { slug } of docs) {
  assert.ok(ids.has('docs/' + slug + '.html') && paths.includes('docs/raw/' + slug + '.md'), '缺少文档 ' + slug);
}
let checked = 0;
for (const [file, href] of links) {
  if (/^https?:\/\//.test(href)) continue;
  const target = new URL(href, base + file);
  assert.ok(target.href.startsWith(base), '链接超出发布目录 ' + file + ' ' + href);
  const path = decodeURIComponent(target.pathname.slice('/mori/'.length));
  assert.ok(paths.includes(path), '缺少文件 ' + file + ' ' + href);
  const frag = decodeURIComponent(target.hash.slice(1));
  if (frag && ids.has(path)) assert.ok(ids.get(path).has(frag), '缺少锚点 ' + file + ' ' + href);
  checked++;
}
console.log('站点检查通过', ids.size, '个页面，', docs.length, '篇文档，', checked, '处站内引用');
