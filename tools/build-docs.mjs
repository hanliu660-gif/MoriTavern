#!/usr/bin/env node
// MoriTavern 静态文档站生成器（零外部依赖，将 docs-site/content/*.md 构建为 site/docs/*.html）。
// 生成的静态站同时供 Huyasi OTA（ota.huyasi.top/mori/docs/）与 GitHub Pages 直接托管。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const SRC_DIR = path.join(ROOT, 'docs-site', 'content');
const OUT_DIR = path.join(ROOT, 'site', 'docs');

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

function renderInline(md) {
  let out = escHtml(md);
  out = out.replace(/`([^`]+)`/g, '<code>$1</code>');
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  out = out.replace(/\*([^*]+)\*/g, '<em>$1</em>');
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, label, href) => {
    const isExt = /^https?:\/\//i.test(href);
    const extra = isExt ? ' target="_blank" rel="noopener"' : '';
    return `<a href="${href}"${extra}>${label}</a>`;
  });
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

    // Heading
    const heading = line.match(/^(#{1,3})\s+(.+)$/);
    if (heading) {
      const level = heading[1].length;
      const rawTitle = heading[2].trim();
      const id = uniqueId(rawTitle);
      if (level === 2 || level === 3) {
        toc.push({ level, id, text: rawTitle.replace(/`/g, '') });
      }
      html.push(`<h${level} id="${id}">${renderInline(rawTitle)}</h${level}>`);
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
      html.push(`<div class="table-wrap"><table>${thead}${tbody}</table></div>`);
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
      && !/^(#{1,3}\s|```|\s*[-*]\s+|\s*\d+\.\s+|\s*>|\s*\|)/.test(lines[i])
    ) {
      para.push(lines[i].trim());
      i++;
    }
    html.push(`<p>${renderInline(para.join(' '))}</p>`);
  }

  return { html: html.join('\n'), toc };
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
            `<a class="nav-link${p.slug === page.slug ? ' active' : ''}" href="./${p.slug}.html">${escHtml(p.title)}</a>`,
        )
        .join('')}</div>`,
    )
    .join('');

  const tocHtml = page.toc.length
    ? page.toc
        .map(
          (t) => `<a class="toc-link lvl-${t.level}" href="#${t.id}">${escHtml(t.text)}</a>`,
        )
        .join('')
    : '<span class="toc-empty">本页无二级目录</span>';

  const curIdx = pages.findIndex((p) => p.slug === page.slug);
  const prev = curIdx > 0 ? pages[curIdx - 1] : null;
  const next = curIdx >= 0 && curIdx + 1 < pages.length ? pages[curIdx + 1] : null;
  const pagerHtml = `<nav class="pager">${
    prev
      ? `<a class="pager-card" href="./${prev.slug}.html"><small>← 上一篇</small><strong>${escHtml(prev.title)}</strong></a>`
      : '<span></span>'
  }${
    next
      ? `<a class="pager-card next" href="./${next.slug}.html"><small>下一篇 →</small><strong>${escHtml(next.title)}</strong></a>`
      : '<span></span>'
  }</nav>`;

  return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>${escHtml(page.title)} — MoriTavern 官方文档</title>
  <meta name="description" content="${escHtml(page.description)}" />
  <link rel="icon" href="../favicon.ico" />
  <style>
    :root {
      --bg: #faf5ea;
      --surface: #f2e7d2;
      --card: #fffaf0;
      --ink: #2b1e12;
      --ink-soft: #564230;
      --muted: #7a634c;
      --line: #d6c2a0;
      --accent: #b37a1e;
      --accent-soft: rgba(179, 122, 30, 0.13);
      --code-bg: #221a14;
      --code-ink: #f3e9d8;
      --font-sans: "PingFang SC", "Microsoft YaHei UI", "Segoe UI", system-ui, sans-serif;
      --font-mono: "JetBrains Mono", "Cascadia Mono", Consolas, monospace;
    }
    html[data-theme="dark"] {
      --bg: #130e0a;
      --surface: #1b1510;
      --card: #221a14;
      --ink: #f2e8d6;
      --ink-soft: #cfc0a8;
      --muted: #9a8a74;
      --line: #3c2f22;
      --accent: #e0b052;
      --accent-soft: rgba(224, 176, 82, 0.14);
      --code-bg: #0e0a07;
      --code-ink: #f3e9d8;
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      background: var(--bg);
      color: var(--ink);
      font-family: var(--font-sans);
      line-height: 1.75;
    }
    a { color: var(--accent); text-decoration: none; }
    a:hover { text-decoration: underline; }
    .topbar {
      position: sticky; top: 0; z-index: 30;
      display: flex; align-items: center; justify-content: space-between; gap: 12px;
      padding: 10px 20px;
      border-bottom: 1px solid var(--line);
      background: var(--surface);
    }
    .brand { display: flex; align-items: center; gap: 10px; font-weight: 800; color: var(--ink); }
    .brand img { width: 28px; height: 28px; border-radius: 7px; }
    .top-right { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
    .search-box { position: relative; }
    .search-input {
      width: 220px; padding: 6px 11px; border-radius: 999px;
      border: 1px solid var(--line); background: var(--card); color: var(--ink);
      font-size: 13px; outline: none;
    }
    .search-input:focus { border-color: var(--accent); }
    .search-results {
      position: absolute; top: 112%; right: 0; width: 320px; max-height: 360px; overflow: auto;
      border-radius: 12px; border: 1px solid var(--line); background: var(--card);
      box-shadow: 0 12px 30px rgba(0,0,0,0.22); display: none; z-index: 40;
    }
    .search-results.open { display: block; }
    .search-hit { display: block; padding: 10px 12px; border-bottom: 1px solid var(--line); color: var(--ink); }
    .search-hit:hover { background: var(--accent-soft); text-decoration: none; }
    .search-hit small { display: block; color: var(--muted); font-size: 12px; }
    .pill-btn {
      padding: 5px 11px; border-radius: 999px; border: 1px solid var(--line);
      background: var(--card); color: var(--ink); font-size: 12.5px; font-weight: 700; cursor: pointer;
    }
    .layout {
      max-width: 1360px; margin: 0 auto;
      display: grid; grid-template-columns: 248px minmax(0, 1fr) 220px;
      gap: 28px; padding: 24px 20px 64px;
    }
    .sidebar { position: sticky; top: 72px; align-self: start; }
    .nav-group { margin-bottom: 18px; }
    .nav-group-title {
      font-size: 12px; font-weight: 800; letter-spacing: 0.06em;
      color: var(--muted); text-transform: uppercase; margin-bottom: 6px; padding-left: 10px;
    }
    .nav-link {
      display: block; padding: 7px 10px; border-radius: 8px;
      color: var(--ink-soft); font-size: 14px; font-weight: 600; margin-bottom: 2px;
    }
    .nav-link:hover { background: var(--accent-soft); text-decoration: none; color: var(--ink); }
    .nav-link.active { background: var(--accent-soft); color: var(--accent); font-weight: 800; }
    .article {
      min-width: 0; background: var(--card); border: 1px solid var(--line);
      border-radius: 16px; padding: 28px 34px;
    }
    .article h1 { margin-top: 0; font-size: 28px; line-height: 1.3; }
    .article h2 { margin-top: 32px; padding-bottom: 6px; border-bottom: 1px solid var(--line); font-size: 20px; }
    .article h3 { margin-top: 22px; font-size: 16.5px; }
    .article p, .article li { color: var(--ink-soft); font-size: 15px; }
    .article code {
      font-family: var(--font-mono); font-size: 13px;
      padding: 1px 6px; border-radius: 5px; background: var(--accent-soft); color: var(--ink);
    }
    .code-wrap { margin: 14px 0; border-radius: 12px; overflow: hidden; border: 1px solid var(--line); }
    .code-bar {
      display: flex; justify-content: space-between; align-items: center;
      padding: 6px 12px; background: #2d2219; color: #cbbca3; font-size: 12px; font-family: var(--font-mono);
    }
    .copy-code {
      border: 1px solid rgba(255,255,255,0.22); background: rgba(255,255,255,0.08);
      color: #f3e9d8; border-radius: 6px; padding: 2px 9px; font-size: 11.5px; cursor: pointer;
    }
    .code-wrap pre { margin: 0; padding: 14px 16px; background: var(--code-bg); color: var(--code-ink); overflow: auto; }
    .code-wrap pre code { background: transparent; color: inherit; padding: 0; font-size: 13px; line-height: 1.6; }
    .table-wrap { overflow-x: auto; margin: 14px 0; }
    table { width: 100%; border-collapse: collapse; font-size: 14px; }
    th, td { padding: 10px 12px; border-bottom: 1px solid var(--line); text-align: left; vertical-align: top; }
    th { background: var(--accent-soft); color: var(--ink); font-weight: 800; }
    blockquote {
      margin: 14px 0; padding: 10px 14px; border-left: 4px solid var(--accent);
      background: var(--accent-soft); border-radius: 0 10px 10px 0;
    }
    blockquote p { margin: 4px 0; }
    .toc { position: sticky; top: 72px; align-self: start; font-size: 13px; }
    .toc-title { font-weight: 800; color: var(--muted); margin-bottom: 8px; }
    .toc-link { display: block; padding: 4px 0; color: var(--ink-soft); }
    .toc-link.lvl-3 { padding-left: 12px; font-size: 12.5px; color: var(--muted); }
    .toc-empty { color: var(--muted); font-size: 12px; }
    .pager {
      margin-top: 32px; padding-top: 20px; border-top: 1px solid var(--line);
      display: grid; grid-template-columns: 1fr 1fr; gap: 14px;
    }
    .pager-card {
      display: flex; flex-direction: column; padding: 12px 14px;
      border-radius: 12px; border: 1px solid var(--line); background: var(--surface); color: var(--ink);
    }
    .pager-card.next { text-align: right; }
    .pager-card small { color: var(--muted); font-size: 12px; }
    @media (max-width: 1080px) {
      .layout { grid-template-columns: 220px minmax(0, 1fr); }
      .toc { display: none; }
    }
    @media (max-width: 780px) {
      .layout { grid-template-columns: 1fr; padding: 14px 12px 48px; }
      .sidebar { position: static; background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 12px; }
      .article { padding: 18px 16px; }
      .search-input { width: 150px; }
      .pager { grid-template-columns: 1fr; }
    }
  </style>
</head>
<body>
  <header class="topbar">
    <a class="brand" href="./index.html">
      <img src="../logo.png" alt="MoriTavern" />
      <span>MoriTavern 官方文档</span>
    </a>
    <div class="top-right">
      <div class="search-box">
        <input id="doc-search" class="search-input" type="search" placeholder="搜索文档与 API…" autocomplete="off" />
        <div id="search-results" class="search-results"></div>
      </div>
      <a class="pill-btn" href="../index.html">← 返回下载页</a>
      <a class="pill-btn" href="https://github.com/hanliu660-gif/MoriTavern" target="_blank" rel="noopener">GitHub ↗</a>
      <button type="button" id="theme-btn" class="pill-btn">🌙 黑夜</button>
    </div>
  </header>

  <div class="layout">
    <aside class="sidebar" aria-label="文档导航">${sidebarHtml}</aside>
    <main class="article">
      ${page.html}
      ${pagerHtml}
    </main>
    <aside class="toc" aria-label="本页目录">
      <div class="toc-title">本页目录</div>
      ${tocHtml}
    </aside>
  </div>

  <script>
    (function () {
      const root = document.documentElement;
      const btn = document.getElementById('theme-btn');
      function applyDark(dark) {
        if (dark) root.setAttribute('data-theme', 'dark');
        else root.removeAttribute('data-theme');
        btn.textContent = dark ? '☀️ 浅色' : '🌙 黑夜';
        try { localStorage.setItem('mori_site_dark', dark ? '1' : '0'); } catch (_) {}
      }
      let isDark = false;
      try { isDark = localStorage.getItem('mori_site_dark') === '1'; } catch (_) {}
      applyDark(isDark);
      btn.addEventListener('click', function () { isDark = !isDark; applyDark(isDark); });

      document.querySelectorAll('.copy-code').forEach(function (b) {
        b.addEventListener('click', function () {
          const code = b.closest('.code-wrap').querySelector('pre code');
          if (!code || !navigator.clipboard) return;
          navigator.clipboard.writeText(code.textContent || '').then(function () {
            const old = b.textContent; b.textContent = '已复制 ✓';
            setTimeout(function () { b.textContent = old; }, 1400);
          });
        });
      });

      const INDEX = ${searchIndexJson};
      const input = document.getElementById('doc-search');
      const panel = document.getElementById('search-results');
      input.addEventListener('input', function () {
        const q = input.value.trim().toLowerCase();
        if (!q) { panel.classList.remove('open'); panel.innerHTML = ''; return; }
        const hits = INDEX.filter(function (it) {
          return it.title.toLowerCase().includes(q) || it.text.toLowerCase().includes(q);
        }).slice(0, 8);
        panel.innerHTML = hits.length
          ? hits.map(function (h) {
              return '<a class="search-hit" href="./' + h.slug + '.html"><strong>' + h.title + '</strong><small>' + h.description + '</small></a>';
            }).join('')
          : '<div class="search-hit"><small>未找到匹配文档</small></div>';
        panel.classList.add('open');
      });
      document.addEventListener('click', function (e) {
        if (!e.target.closest('.search-box')) panel.classList.remove('open');
      });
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
  const files = fs.readdirSync(SRC_DIR).filter((f) => f.endsWith('.md'));
  const pages = files.map((file) => {
    const raw = fs.readFileSync(path.join(SRC_DIR, file), 'utf8');
    const { meta, body } = parseFrontmatter(raw);
    const slug = file.replace(/\.md$/i, '');
    const { html, toc } = renderMarkdown(body);
    return {
      slug,
      title: meta.title || slug,
      section: meta.section || '文档',
      order: Number(meta.order || 99),
      description: meta.description || '',
      html,
      toc,
      plainText: body.replace(/[#`>*_[\]()]/g, ' ').replace(/\s+/g, ' ').slice(0, 1200),
    };
  });
  pages.sort((a, b) => a.order - b.order || a.slug.localeCompare(b.slug));

  const searchIndexJson = JSON.stringify(
    pages.map((p) => ({
      slug: p.slug,
      title: p.title,
      description: p.description,
      text: p.plainText,
    })),
  ).replace(/</g, '\\u003c');

  for (const page of pages) {
    const outPath = path.join(OUT_DIR, `${page.slug}.html`);
    fs.writeFileSync(outPath, buildHtml(page, pages, searchIndexJson), 'utf8');
  }
  console.log(`Built ${pages.length} docs pages into ${OUT_DIR}`);
}

main();
