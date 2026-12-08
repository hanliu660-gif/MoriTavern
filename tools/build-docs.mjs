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
  <link rel="stylesheet" href="../assets/docs-page.css" data-page-css="docs" />
</head>
<body data-mori-page="docs">
  <header class="site-header">
    <div class="site-header-inner">
      <a class="site-brand" href="../index.html">
        <img src="../logo.png" alt="MoriTavern 图标" width="32" height="32" />
        <span class="site-brand-name">
          <span>MoriTavern<span class="site-brand-extra"> · 森屿酒馆</span></span>
          <span id="nav-ver" class="ver-pill">${escHtml(APP_VER)}</span>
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
          <li class="menu-mobile-only"><a href="${REPO_URL}" target="_blank" rel="noopener">GitHub ↗</a></li>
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
  <script src="../assets/site-pages.js"></script>
  <script src="../assets/site-shell.js"></script>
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
  );
  fs.writeFileSync(path.join(OUT_DIR, 'search-index.json'), searchIndexJson, 'utf8');

  for (const page of pages) {
    const outPath = path.join(OUT_DIR, `${page.slug}.html`);
    fs.writeFileSync(outPath, buildHtml(page, pages), 'utf8');
    const rawOutPath = path.join(RAW_DIR, `${page.slug}.md`);
    fs.writeFileSync(rawOutPath, page.rawBody, 'utf8');
  }
  console.log(`Built ${pages.length} docs pages (+ raw .md) into ${OUT_DIR}`);
}

main();
