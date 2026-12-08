#!/usr/bin/env node
// MoriTavern 静态文档站生成器（零外部依赖，将 docs-site/content/*.md 构建为 site/docs/*.html 与 site/docs/raw/*.md）。
// 生成的静态站同时供 Huyasi OTA（ota.huyasi.top/mori/docs/）与 GitHub Pages 直接托管。
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const SRC_DIR = path.join(ROOT, 'docs-site', 'content');
const OUT_DIR = path.join(ROOT, 'site', 'docs');
const RAW_DIR = path.join(OUT_DIR, 'raw');
const REPO_URL = 'https://github.com/hanliu660-gif/MoriTavern';
const APP_VER = (() => {
  try {
    const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, 'web', 'package.json'), 'utf8'));
    if (pkg && typeof pkg.version === 'string' && pkg.version.trim()) return `v${pkg.version.trim()}`;
  } catch (_) {}
  return 'v0.4.13';
})();

function escHtml(s) {
  return String(s)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function slugify(text) {
  return text
    .trim()
    .toLowerCase()
    .replace(/[`*_~()[\]{}?!.:;,/\\]+/g, '')
    .replace(/\s+/g, '-')
    .replace(/-+/g, '-') || 'sec';
}

function parseFrontmatter(raw) {
  const m = raw.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n([\s\S]*)$/);
  if (!m) return { meta: {}, body: raw };
  const meta = {};
  for (const line of m[1].split(/\r?\n/)) {
    const idx = line.indexOf(':');
    if (idx > 0) {
      const k = line.slice(0, idx).trim();
      const v = line.slice(idx + 1).trim();
      meta[k] = v;
    }
  }
  return { meta, body: m[2] };
}

function getLastUpdated(filePath) {
  try {
    const rel = path.relative(ROOT, filePath).split(path.sep).join('/');
    const out = execFileSync('git', ['log', '-1', '--format=%cs', '--', rel], {
      cwd: ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim();
    if (out) return out;
  } catch (_) {}
  try {
    return fs.statSync(filePath).mtime.toISOString().slice(0, 10);
  } catch (_) {
    return '2026-12-08';
  }
}

function renderInline(md) {
  // 先保护行内代码，避免内部 * 或 [ ] 被二次解析
  const codeSlots = [];
  const masked = String(md).replace(/`([^`]+)`/g, (_, code) => {
    const idx = codeSlots.length;
    codeSlots.push(`<code>${escHtml(code)}</code>`);
    return `\u0000CODE${idx}\u0000`;
  });

  let out = escHtml(masked);
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  out = out.replace(/\*([^*]+)\*/g, '<em>$1</em>');
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label, href) => {
    const isExt = /^https?:\/\//i.test(href);
    const extra = isExt ? ' target="_blank" rel="noopener"' : '';
    return `<a href="${href}"${extra}>${label}</a>`;
  });
  out = out.replace(/\u0000CODE(\d+)\u0000/g, (_, idx) => codeSlots[Number(idx)] || '');
  return out;
}

function renderMarkdown(md) {
  const lines = md.replace(/\r\n/g, '\n').split('\n');
  const html = [];
  const toc = [];
  let i = 0;
  const usedIds = new Map();

  function uniqueId(title) {
    const base = slugify(title);
    const n = (usedIds.get(base) || 0) + 1;
    usedIds.set(base, n);
    return n === 1 ? base : `${base}-${n}`;
  }

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }

    // Horizontal rule
    if (/^\s*---+\s*$/.test(line)) {
      html.push('<hr />');
      i++;
      continue;
    }

    // Fenced code block
    const fence = line.match(/^```([a-zA-Z0-9_-]*)\s*$/);
    if (fence) {
      const lang = fence[1] || 'text';
      const codeLines = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) {
        codeLines.push(lines[i]);
        i++;
      }
      i++;
      html.push(
        `<div class="code-wrap"><div class="code-bar"><span>${escHtml(lang)}</span><button type="button" class="copy-code">复制</button></div><pre><code>${escHtml(codeLines.join('\n'))}</code></pre></div>`,
      );
      continue;
    }

    // Heading (h1 ~ h4)
    const heading = line.match(/^(#{1,4})\s+(.+)$/);
    if (heading) {
      const level = heading[1].length;
      const rawTitle = heading[2].trim();
      const id = uniqueId(rawTitle);
      if (level === 2 || level === 3) {
        toc.push({ level, id, text: rawTitle.replace(/`/g, '') });
      }
      const anchor = level >= 2
        ? `<a class="heading-anchor" href="#${id}" aria-label="链接到此节">#</a>`
        : '';
      html.push(`<h${level} id="${id}">${renderInline(rawTitle)}${anchor}</h${level}>`);
      i++;
      continue;
    }

    // Table
    if (line.trim().startsWith('|') && i + 1 < lines.length && /^\s*\|[-:\s|]+\|\s*$/.test(lines[i + 1])) {
      const headers = line.trim().slice(1, -1).split('|').map((c) => c.trim());
      i += 2;
      const rows = [];
      while (i < lines.length && lines[i].trim().startsWith('|')) {
        rows.push(lines[i].trim().slice(1, -1).split('|').map((c) => c.trim()));
        i++;
      }
      const thead = `<thead><tr>${headers.map((h) => `<th>${renderInline(h)}</th>`).join('')}</tr></thead>`;
      const tbody = `<tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${renderInline(c)}</td>`).join('')}</tr>`).join('')}</tbody>`;
      html.push(`<div class="table-wrap" tabindex="0" role="region" aria-label="文档数据表格"><table>${thead}${tbody}</table></div>`);
      continue;
    }

    // Blockquote
    if (line.trim().startsWith('>')) {
      const bq = [];
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        bq.push(lines[i].trim().replace(/^>\s?/, ''));
        i++;
      }
      html.push(`<blockquote>${bq.map((l) => `<p>${renderInline(l)}</p>`).join('')}</blockquote>`);
      continue;
    }

    // Unordered list
    if (/^\s*[-*]\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*]\s+/, ''));
        i++;
      }
      html.push(`<ul>${items.map((it) => `<li>${renderInline(it)}</li>`).join('')}</ul>`);
      continue;
    }

    // Ordered list
    if (/^\s*\d+\.\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ''));
        i++;
      }
      html.push(`<ol>${items.map((it) => `<li>${renderInline(it)}</li>`).join('')}</ol>`);
      continue;
    }

    // Paragraph
    const para = [];
    while (
      i < lines.length
      && lines[i].trim()
      && !/^(#{1,4}\s|```|\s*---+\s*$|\s*[-*]\s+|\s*\d+\.\s+|\s*>|\s*\|)/.test(lines[i])
    ) {
      para.push(lines[i].trim());
      i++;
    }
    html.push(`<p>${renderInline(para.join(' '))}</p>`);
  }

  return { html: html.join('\n'), toc };
}

function getActiveTopNav(slug) {
  if (slug === 'agent-workspace') return 'agent';
  if (slug === 'sync-server') return 'sync';
  if (slug === 'widget-plugin-sdk') return 'api';
  if (slug === 'changelog') return 'changelog';
  return 'docs';
}

function buildHtml(page, pages, searchIndexJson) {
  const sections = [];
  const bySec = new Map();
  for (const p of pages) {
    if (!bySec.has(p.section)) {
      bySec.set(p.section, []);
      sections.push(p.section);
    }
    bySec.get(p.section).push(p);
  }

  const sidebarHtml = sections
    .map(
      (sec) => `<div class="nav-group"><div class="nav-group-title">${escHtml(sec)}</div>${bySec
        .get(sec)
        .map(
          (p) =>
            `<a class="nav-link${p.slug === page.slug ? ' active' : ''}" href="./${p.slug}.html"${p.slug === page.slug ? ' aria-current="page"' : ''}>${escHtml(p.title)}</a>`,
        )
        .join('')}</div>`,
    )
    .join('');

  const tocHtml = page.toc.length
    ? page.toc
        .map(
          (t) => `<a class="toc-link lvl-${t.level}" href="#${t.id}" data-toc-target="${t.id}">${escHtml(t.text)}</a>`,
        )
        .join('')
    : '<span class="toc-empty">本页无二级目录</span>';

  const curIdx = pages.findIndex((p) => p.slug === page.slug);
  const prev = curIdx > 0 ? pages[curIdx - 1] : null;
  const next = curIdx >= 0 && curIdx + 1 < pages.length ? pages[curIdx + 1] : null;
  const pagerHtml = `<nav class="pager" aria-label="文档翻页">${
    prev
      ? `<a class="pager-card" href="./${prev.slug}.html"><small>← 上一篇</small><strong>${escHtml(prev.title)}</strong></a>`
      : '<span></span>'
  }${
    next
      ? `<a class="pager-card next" href="./${next.slug}.html"><small>下一篇 →</small><strong>${escHtml(next.title)}</strong></a>`
      : '<span></span>'
  }</nav>`;

  const topKey = getActiveTopNav(page.slug);
  const navCurrent = (key) => (topKey === key ? ' aria-current="page"' : '');
  const safeRawMd = page.rawBody.replace(/<\/script>/gi, '<\\/script>');
  const editUrl = `${REPO_URL}/blob/main/docs-site/content/${page.slug}.md`;

  return `<!DOCTYPE html>
<html lang="zh-CN" data-palette="mori">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <meta name="color-scheme" content="light dark" />
  <script>
    (function () {
      try {
        var r = document.documentElement;
        var p = localStorage.getItem('mori_site_palette');
        if (p && ['mori','synth','clay','aqua','glass'].indexOf(p) !== -1) r.setAttribute('data-palette', p);
        var s = localStorage.getItem('mori_site_color_scheme');
        if (s !== 'dark' && s !== 'light') {
          var leg = localStorage.getItem('mori_site_dark');
          if (leg === '1') s = 'dark';
          else if (leg === '0') s = 'light';
        }
        var m = document.querySelector('meta[name="color-scheme"]');
        if (m) m.content = s || 'light dark';
        var dark = s === 'dark' || (!s && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
        if (dark) r.setAttribute('data-theme', 'dark');
        else r.removeAttribute('data-theme');
      } catch (_) {}
    })();
  </script>
  <title>${escHtml(page.title)} — MoriTavern 官方文档</title>
  <meta name="description" content="${escHtml(page.description)}" />
  <link rel="icon" href="../favicon.ico" />
  <link rel="stylesheet" href="../assets/site-common.css" />
  <style>
    .docs-layout {
      max-inline-size: 1360px;
      margin-inline: auto;
      display: grid;
      grid-template-columns: 262px minmax(0, 1fr) 226px;
      gap: 24px;
      padding: 22px 18px 72px;
      align-items: start;
    }

    .sidebar {
      position: sticky;
      inset-block-start: 74px;
      max-block-size: calc(100dvh - 96px);
      overflow-y: auto;
      border-radius: var(--radius-lg);
      border: 1px solid var(--line-strong);
      background: var(--paper-grad);
      box-shadow: var(--card-shadow);
      padding: 16px 14px;
    }

    .search-box {
      position: relative;
      margin-block-end: 14px;
    }
    .search-input {
      inline-size: 100%;
      padding: 8px 34px 8px 12px;
      border-radius: 10px;
      border: 1px solid var(--line);
      background: var(--surface-well);
      color: var(--ink);
      font-size: 13px;
      font-family: inherit;
    }
    html[data-palette="synth"] .search-input { color: var(--oled-ink); }
    .search-input::placeholder { color: var(--ink-muted); }
    .search-kbd {
      position: absolute;
      inset-inline-end: 9px;
      inset-block-start: 50%;
      transform: translateY(-50%);
      font-family: var(--font-mono);
      font-size: 11px;
      color: var(--ink-muted);
      border: 1px solid var(--line);
      border-radius: 5px;
      padding: 0 5px;
      pointer-events: none;
    }
    .search-results {
      position: absolute;
      inset-block-start: calc(100% + 6px);
      inset-inline: 0;
      max-block-size: 360px;
      overflow: auto;
      border-radius: 12px;
      border: 1px solid var(--line-strong);
      background: var(--paper);
      box-shadow: 0 14px 32px rgba(0, 0, 0, 0.28);
      display: none;
      z-index: 45;
    }
    .search-results.open { display: block; }
    .search-hit {
      display: block;
      padding: 10px 12px;
      border-block-end: 1px solid var(--line);
      color: var(--ink);
    }
    .search-hit:last-child { border-block-end: 0; }
    .search-hit:hover { background: var(--accent-soft); text-decoration: none; }
    .search-hit-sec {
      font-size: 10.5px;
      font-weight: 800;
      color: var(--accent);
      display: block;
      margin-block-end: 2px;
    }
    .search-hit strong { font-size: 13.5px; display: block; }
    .search-hit small { display: block; color: var(--ink-muted); font-size: 12px; line-height: 1.45; margin-block-start: 2px; }

    .nav-group { margin-block-end: 16px; }
    .nav-group:last-child { margin-block-end: 0; }
    .nav-group-title {
      font-size: 11.5px;
      font-weight: 800;
      letter-spacing: 0.06em;
      color: var(--ink-muted);
      text-transform: uppercase;
      margin-block-end: 6px;
      padding-inline-start: 10px;
    }
    .nav-link {
      display: block;
      padding: 7px 10px;
      border-radius: 9px;
      color: var(--ink-soft);
      font-size: 13.5px;
      font-weight: 600;
      margin-block-end: 2px;
      border-inline-start: 3px solid transparent;
      transition: background-color 0.14s ease, color 0.14s ease;
    }
    .nav-link:hover { background: var(--accent-soft); text-decoration: none; color: var(--ink); }
    .nav-link.active {
      background: var(--accent-soft);
      color: var(--accent);
      font-weight: 800;
      border-inline-start-color: var(--accent);
    }

    /* 正文卡片 */
    .article {
      min-inline-size: 0;
      border-radius: var(--radius-lg);
      border: 1px solid var(--line-strong);
      background: var(--paper-grad);
      box-shadow: var(--card-shadow);
      padding: 28px 36px 32px;
    }
    .article-toolbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      margin-block-end: 14px;
      padding-block-end: 12px;
      border-block-end: 1px dashed var(--line);
    }
    .article-sec-pill {
      font-size: 12px;
      font-weight: 800;
      color: var(--accent);
      background: var(--accent-soft);
      border: 1px solid var(--line);
      border-radius: 999px;
      padding: 2px 10px;
    }
    .md-actions {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
    }
    .md-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 4px 11px;
      border-radius: 999px;
      border: 1px solid var(--line);
      background: var(--btn-ghost-bg);
      color: var(--ink-soft);
      font-size: 12px;
      font-weight: 700;
      font-family: inherit;
      cursor: pointer;
      transition: border-color 0.14s ease, color 0.14s ease;
    }
    .md-btn:hover { border-color: var(--accent); color: var(--ink); text-decoration: none; }

    .article h1 {
      margin: 0 0 14px;
      font-family: var(--font-serif);
      font-size: clamp(24px, 3vw, 31px);
      line-height: 1.28;
    }
    .article h2 {
      margin: 34px 0 12px;
      padding-block-end: 7px;
      border-block-end: 1px solid var(--line);
      font-family: var(--font-serif);
      font-size: 20.5px;
      scroll-margin-top: 84px;
    }
    .article h3 {
      margin: 24px 0 8px;
      font-size: 16.5px;
      scroll-margin-top: 84px;
    }
    .article h4 {
      margin: 18px 0 6px;
      font-size: 15px;
      scroll-margin-top: 84px;
    }
    .heading-anchor {
      margin-inline-start: 7px;
      color: var(--ink-muted);
      opacity: 0;
      font-weight: 700;
      font-family: var(--font-mono);
      transition: opacity 0.14s ease, color 0.14s ease;
    }
    .article :is(h2, h3, h4):hover .heading-anchor,
    .heading-anchor:focus-visible {
      opacity: 1;
      color: var(--accent);
      text-decoration: none;
    }
    .article p, .article li { color: var(--ink-soft); font-size: 15px; line-height: 1.78; }
    .article a { color: var(--accent); font-weight: 600; text-decoration: underline; text-underline-offset: 3px; }
    .article .md-btn,
    .article .pager-card,
    .article .heading-anchor,
    .article .doc-meta-bar a { text-decoration: none; }
    .article .doc-meta-bar a:hover { text-decoration: underline; }
    .article hr { border: 0; border-block-start: 1px dashed var(--line); margin: 24px 0; }
    .article code {
      font-family: var(--font-mono);
      font-size: 13px;
      padding: 1px 6px;
      border-radius: 5px;
      background: var(--accent-soft);
      color: var(--ink);
    }

    .code-wrap {
      margin: 14px 0;
      border-radius: 12px;
      overflow: hidden;
      border: 1px solid var(--line);
    }
    .code-bar {
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 6px 12px;
      background: var(--code-bar);
      color: #cbbca3;
      font-size: 12px;
      font-family: var(--font-mono);
    }
    .copy-code {
      border: 1px solid rgba(255, 255, 255, 0.22);
      background: rgba(255, 255, 255, 0.08);
      color: #f3e9d8;
      border-radius: 6px;
      padding: 2px 9px;
      font-size: 11.5px;
      font-family: inherit;
      cursor: pointer;
    }
    .code-wrap pre {
      margin: 0;
      padding: 14px 16px;
      background: var(--code-bg);
      color: var(--code-ink);
      overflow-x: auto;
    }
    .code-wrap pre code {
      background: transparent;
      color: inherit;
      padding: 0;
      font-size: 13px;
      line-height: 1.62;
    }

    .article .table-wrap { margin: 14px 0; }
    .article table { font-size: 14px; }
    .article th, .article td {
      padding: 10px 12px;
      border-block-end: 1px solid var(--line);
      text-align: left;
      vertical-align: top;
    }
    .article th { background: var(--accent-soft); color: var(--ink); font-weight: 800; }
    .article td { color: var(--ink-soft); }

    blockquote {
      margin: 14px 0;
      padding: 10px 14px;
      border-inline-start: 4px solid var(--accent);
      background: var(--accent-soft);
      border-radius: 0 10px 10px 0;
    }
    blockquote p { margin: 4px 0; }

    .doc-meta-bar {
      margin-block-start: 28px;
      padding-block-start: 14px;
      border-block-start: 1px dashed var(--line);
      display: flex;
      flex-wrap: wrap;
      justify-content: space-between;
      align-items: center;
      gap: 10px;
      font-size: 12.5px;
      color: var(--ink-muted);
    }

    .pager {
      margin-block-start: 16px;
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 14px;
    }
    .pager-card {
      display: flex;
      flex-direction: column;
      gap: 3px;
      padding: 12px 15px;
      border-radius: 12px;
      border: 1px solid var(--line);
      background: var(--surface);
      color: var(--ink);
      transition: border-color 0.14s ease, transform 0.14s ease;
    }
    .pager-card:hover { border-color: var(--accent); transform: translateY(-1px); }
    .pager-card.next { text-align: right; }
    .pager-card small { color: var(--ink-muted); font-size: 12px; }

    /* 右侧本页目录（含滚动高亮） */
    .toc {
      position: sticky;
      inset-block-start: 74px;
      max-block-size: calc(100dvh - 96px);
      overflow-y: auto;
      border-radius: var(--radius);
      border: 1px solid var(--line);
      background: var(--paper-grad);
      box-shadow: var(--card-shadow);
      padding: 14px 14px;
      font-size: 12.5px;
    }
    .toc-title {
      font-weight: 800;
      color: var(--ink-muted);
      margin-block-end: 8px;
      letter-spacing: 0.04em;
    }
    .toc-link {
      display: block;
      padding: 4px 0 4px 10px;
      border-inline-start: 2px solid transparent;
      color: var(--ink-soft);
      line-height: 1.45;
      transition: color 0.14s ease, border-color 0.14s ease;
    }
    .toc-link:hover { color: var(--ink); text-decoration: none; }
    .toc-link.active {
      color: var(--accent);
      border-inline-start-color: var(--accent);
      font-weight: 700;
    }
    .toc-link.lvl-3 { padding-inline-start: 20px; font-size: 12px; color: var(--ink-muted); }
    .toc-empty { color: var(--ink-muted); font-size: 12px; }

    @media (max-width: 1120px) {
      .docs-layout { grid-template-columns: 238px minmax(0, 1fr); }
      .toc { display: none; }
    }
    @media (max-width: 800px) {
      .docs-layout { grid-template-columns: minmax(0, 1fr); padding: 14px 10px 48px; gap: 14px; }
      .sidebar { position: static; max-block-size: none; }
      .article { padding: 18px 15px 22px; border-radius: var(--radius); }
      .pager { grid-template-columns: minmax(0, 1fr); }
      .palette-dots { display: none; }
    }
  </style>
</head>
<body>
  <header class="site-header">
    <div class="site-header-inner">
      <a class="site-brand" href="../index.html">
        <img src="../logo.png" alt="MoriTavern 图标" />
        <span class="site-brand-name">
          <span>MoriTavern 文档</span>
          <span class="ver-pill">${escHtml(APP_VER)}</span>
        </span>
      </a>

      <nav class="site-nav" aria-label="主导航">
        <button type="button" class="site-menu-btn" popovertarget="site-menu" popovertargetaction="toggle" aria-controls="site-menu">
          <span aria-hidden="true">☰</span>
          <span>菜单</span>
        </button>
        <ul id="site-menu" class="site-menu" popover="auto">
          <li><a href="../index.html">首页</a></li>
          <li><a href="../downloads.html">下载</a></li>
          <li><a href="./index.html"${navCurrent('docs')}>文档</a></li>
          <li><a href="./agent-workspace.html"${navCurrent('agent')}>Agent</a></li>
          <li><a href="./sync-server.html"${navCurrent('sync')}>多端同步</a></li>
          <li><a href="./widget-plugin-sdk.html"${navCurrent('api')}>API</a></li>
          <li><a href="./changelog.html"${navCurrent('changelog')}>更新日志</a></li>
          <li class="menu-mobile-only"><a href="${REPO_URL}" target="_blank" rel="noopener">GitHub 源码 ↗</a></li>
        </ul>
      </nav>

      <div class="site-tools">
        <div class="palette-dots" role="group" aria-label="切换站点皮肤">
          <button type="button" class="palette-dot active" data-set-palette="mori" title="森屿木屋" aria-label="森屿木屋皮肤" style="background:#c69638"></button>
          <button type="button" class="palette-dot" data-set-palette="synth" title="实体合成器" aria-label="实体合成器皮肤" style="background:#ef5a08"></button>
          <button type="button" class="palette-dot" data-set-palette="clay" title="重浮雕陶瓷" aria-label="重浮雕陶瓷皮肤" style="background:#24614b"></button>
          <button type="button" class="palette-dot" data-set-palette="aqua" title="晨露晶透" aria-label="晨露晶透皮肤" style="background:#33b07f"></button>
          <button type="button" class="palette-dot" data-set-palette="glass" title="深海液态玻璃" aria-label="深海液态玻璃皮肤" style="background:#38bdf8"></button>
        </div>
        <button type="button" class="t-pill" data-theme-toggle aria-pressed="false">🌙 黑夜</button>
        <a class="t-pill nav-gh-desktop" href="${REPO_URL}" target="_blank" rel="noopener">GitHub ↗</a>
      </div>
    </div>
  </header>

  <div class="docs-layout">
    <aside class="sidebar" aria-label="文档导航">
      <div class="search-box">
        <input id="doc-search" class="search-input" type="search" placeholder="搜索文档与 API…" autocomplete="off" aria-label="搜索全部文档" />
        <span class="search-kbd" aria-hidden="true">/</span>
        <div id="search-results" class="search-results" role="region" aria-label="搜索结果"></div>
      </div>
      ${sidebarHtml}
    </aside>

    <main class="article">
      <div class="article-toolbar">
        <span class="article-sec-pill">${escHtml(page.section)}</span>
        <div class="md-actions">
          <button type="button" id="copy-page-md" class="md-btn">📋 复制 Markdown</button>
          <a class="md-btn" href="./raw/${page.slug}.md" target="_blank" rel="noopener">查看 .md 原文 ↗</a>
        </div>
      </div>

      ${page.html}

      <div class="doc-meta-bar">
        <span>最后更新于 ${escHtml(page.updatedAt)} · MIT 开源文档</span>
        <a href="${editUrl}" target="_blank" rel="noopener">在 GitHub 上编辑此页 ↗</a>
      </div>
      ${pagerHtml}
    </main>

    <aside class="toc" aria-label="本页目录">
      <div class="toc-title">本页目录</div>
      ${tocHtml}
    </aside>
  </div>

  <script type="text/plain" id="raw-md">${safeRawMd}</script>
  <script src="../assets/site-shell.js"></script>
  <script>
    (function () {
      'use strict';

      // 一键复制整页 Markdown（方便直接粘贴给 AI 协助写卡 / 写扩展）
      const copyMdBtn = document.getElementById('copy-page-md');
      const rawMdEl = document.getElementById('raw-md');
      if (copyMdBtn && rawMdEl) {
        copyMdBtn.addEventListener('click', function () {
          const text = rawMdEl.textContent || '';
          const done = function () {
            const old = copyMdBtn.textContent;
            copyMdBtn.textContent = '已复制 Markdown ✓';
            setTimeout(function () { copyMdBtn.textContent = old; }, 1600);
          };
          if (window.MoriSite && window.MoriSite.copyText) {
            window.MoriSite.copyText(text).then(done).catch(done);
          }
        });
      }

      // 代码块一键复制
      document.querySelectorAll('.copy-code').forEach(function (b) {
        b.addEventListener('click', function () {
          const code = b.closest('.code-wrap').querySelector('pre code');
          if (!code) return;
          const done = function () {
            const old = b.textContent;
            b.textContent = '已复制 ✓';
            setTimeout(function () { b.textContent = old; }, 1400);
          };
          if (window.MoriSite && window.MoriSite.copyText) {
            window.MoriSite.copyText(code.textContent || '').then(done).catch(done);
          }
        });
      });

      // 全站全文即时搜索（支持 / 快捷键定位与 Esc 收起）
      const INDEX = ${searchIndexJson};
      const input = document.getElementById('doc-search');
      const panel = document.getElementById('search-results');

      function esc(str) {
        return String(str).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
      }

      if (input && panel) {
        input.addEventListener('input', function () {
          const q = input.value.trim().toLowerCase();
          if (!q) {
            panel.classList.remove('open');
            panel.innerHTML = '';
            return;
          }
          const hits = INDEX.filter(function (it) {
            return it.title.toLowerCase().includes(q)
              || it.description.toLowerCase().includes(q)
              || it.text.toLowerCase().includes(q);
          }).slice(0, 8);
          panel.innerHTML = hits.length
            ? hits.map(function (h) {
                const pos = h.text.toLowerCase().indexOf(q);
                const snippet = pos >= 0
                  ? '…' + h.text.slice(Math.max(0, pos - 24), pos + 68).trim() + '…'
                  : h.description;
                return '<a class="search-hit" href="./' + h.slug + '.html">'
                  + '<span class="search-hit-sec">' + esc(h.section) + '</span>'
                  + '<strong>' + esc(h.title) + '</strong>'
                  + '<small>' + esc(snippet) + '</small>'
                  + '</a>';
              }).join('')
            : '<div class="search-hit"><small>未找到匹配内容，换个关键词试试</small></div>';
          panel.classList.add('open');
        });

        document.addEventListener('click', function (e) {
          if (!e.target.closest('.search-box')) panel.classList.remove('open');
        });
        document.addEventListener('keydown', function (e) {
          if (e.key === '/' && !/INPUT|TEXTAREA|SELECT/.test((document.activeElement || {}).tagName || '')) {
            e.preventDefault();
            input.focus();
            input.select();
          } else if (e.key === 'Escape' && document.activeElement === input) {
            input.value = '';
            panel.classList.remove('open');
            input.blur();
          }
        });
      }

      // 右侧本页目录滚动联动高亮
      const tocLinks = Array.from(document.querySelectorAll('[data-toc-target]'));
      if (tocLinks.length && typeof IntersectionObserver !== 'undefined') {
        const map = new Map();
        const headings = [];
        tocLinks.forEach(function (link) {
          const id = link.getAttribute('data-toc-target');
          const el = document.getElementById(id);
          if (el) {
            map.set(id, link);
            headings.push(el);
          }
        });
        const setActive = function (id) {
          tocLinks.forEach(function (l) {
            l.classList.toggle('active', l.getAttribute('data-toc-target') === id);
          });
        };
        const io = new IntersectionObserver(function (entries) {
          const visible = entries.filter(function (en) { return en.isIntersecting; });
          if (visible.length) {
            setActive(visible[0].target.id);
          }
        }, { rootMargin: '-80px 0px -70% 0px', threshold: 0 });
        headings.forEach(function (h) { io.observe(h); });
        if (headings[0]) setActive(headings[0].id);
      }
    })();
  </script>
</body>
</html>`;
}

function main() {
  if (!fs.existsSync(SRC_DIR)) {
    throw new Error(`Missing docs source dir: ${SRC_DIR}`);
  }
  fs.mkdirSync(OUT_DIR, { recursive: true });
  fs.mkdirSync(RAW_DIR, { recursive: true });

  const files = fs.readdirSync(SRC_DIR).filter((f) => f.endsWith('.md'));
  const pages = files.map((file) => {
    const filePath = path.join(SRC_DIR, file);
    const raw = fs.readFileSync(filePath, 'utf8');
    const { meta, body } = parseFrontmatter(raw);
    const slug = file.replace(/\.md$/i, '');
    const { html, toc } = renderMarkdown(body);
    return {
      slug,
      title: meta.title || slug,
      section: meta.section || '文档',
      order: Number(meta.order || 99),
      description: meta.description || '',
      updatedAt: meta.updated || getLastUpdated(filePath),
      html,
      toc,
      rawBody: body.trim() + '\n',
      plainText: body.replace(/[#`>*_[\]()|]/g, ' ').replace(/\s+/g, ' ').trim(),
    };
  });
  pages.sort((a, b) => a.order - b.order || a.slug.localeCompare(b.slug));

  const searchIndexJson = JSON.stringify(
    pages.map((p) => ({
      slug: p.slug,
      section: p.section,
      title: p.title,
      description: p.description,
      text: p.plainText,
    })),
  ).replace(/</g, '\\u003c');

  for (const page of pages) {
    const outPath = path.join(OUT_DIR, `${page.slug}.html`);
    fs.writeFileSync(outPath, buildHtml(page, pages, searchIndexJson), 'utf8');
    const rawOutPath = path.join(RAW_DIR, `${page.slug}.md`);
    fs.writeFileSync(rawOutPath, page.rawBody, 'utf8');
  }
  console.log(`Built ${pages.length} docs pages (+ raw .md) into ${OUT_DIR}`);
}

main();
