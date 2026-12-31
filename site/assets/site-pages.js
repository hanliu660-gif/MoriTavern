(() => {
  'use strict';

  function mountDocs({ siteBase }) {
    const copy = document.getElementById('copy-page-md');
    copy.addEventListener('click', async () => {
      const label = copy.textContent;
      copy.disabled = true;
      try {
        await window.MoriSite.copyText(document.getElementById('raw-md').textContent);
        copy.textContent = '已复制 Markdown';
      } catch {
        copy.textContent = '请打开原文手动复制';
      }
      setTimeout(() => { copy.textContent = label; copy.disabled = false; }, 1600);
    });

    const input = document.getElementById('doc-search');
    const results = document.getElementById('search-results');
    const box = input.closest('.search-box');
    const el = (tag, text, cls = '') => {
      const node = document.createElement(tag);
      node.textContent = text;
      node.className = cls;
      return node;
    };
    let index;
    function loadIndex() {
      if (!index) {
        index = fetch(new URL('docs/search-index.json', siteBase)).then(r => {
          if (!r.ok) throw Error('索引不可用');
          return r.json();
        }).catch(() => {
          index = null;
          return null;
        });
      }
      return index;
    }
    async function search() {
      const pages = await loadIndex();
      if (document.activeElement !== input) return;
      const query = input.value.trim().toLowerCase();
      results.replaceChildren();
      results.classList.toggle('open', !!query);
      if (!query) return;
      if (!Array.isArray(pages)) {
        results.append(el('div', '搜索索引暂时无法读取，请打开文档目录。', 'search-hit'));
        return;
      }
      const matches = pages.filter(p => [p.title, p.description, p.text]
        .some(value => value.toLowerCase().includes(query))).slice(0, 8);
      for (const page of matches) {
        const i = page.text.toLowerCase().indexOf(query);
        const snippet = i < 0 ? page.description : '…' + page.text.slice(Math.max(0, i - 24), i + 68).trim() + '…';
        const link = el('a', '', 'search-hit');
        link.href = new URL('docs/' + encodeURIComponent(page.slug) + '.html', siteBase);
        link.append(el('span', page.section, 'search-hit-sec'), el('strong', page.title), el('small', snippet));
        results.append(link);
      }
      if (!matches.length) results.append(el('div', '未找到匹配内容，换个关键词试试。', 'search-hit'));
    }
    input.addEventListener('focus', search);
    input.addEventListener('input', search);
    // 慢网下搜索框可能先于页尾脚本可用，接住这段时间里已经输入的关键词。
    if (document.activeElement === input && input.value.trim()) search();
    document.addEventListener('click', e => {
      if (!box.contains(e.target)) results.classList.remove('open');
    });
    document.addEventListener('keydown', e => {
      if (e.key === '/' && !e.altKey && !e.ctrlKey && !e.metaKey && !e.target.matches('input, textarea, select')) {
        e.preventDefault();
        input.focus();
        input.select();
      } else if (e.key === 'Escape' && box.contains(e.target)) {
        input.value = '';
        results.classList.remove('open');
        input.focus();
        input.blur();
      }
    });

    const links = [...document.querySelectorAll('[data-toc-target]')];
    if (!links.length || !window.IntersectionObserver) return;
    const activate = id => {
      for (const a of links) a.classList.toggle('active', a.dataset.tocTarget === id);
    };
    const observer = new IntersectionObserver(entries => {
      const heading = entries.find(entry => entry.isIntersecting);
      if (heading) activate(heading.target.id);
    }, { rootMargin: '-80px 0px -65% 0px' });
    for (const a of links) {
      const h = document.getElementById(a.dataset.tocTarget);
      if (h) observer.observe(h);
    }
    activate(links[0].dataset.tocTarget);
  }

  const downloads = ctx => window.MoriDownloadCenter.mount(ctx);
  window.MoriPages = { downloads, platforms: downloads, docs: mountDocs };
})();
