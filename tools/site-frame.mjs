// 预渲染站点导航。文档、平台与首页沿用各自相对路径，发布目录可以整体移动。
const repository = 'https://github.com/hanliu660-gif/MoriTavern';
export const scheme = `<script>
    try {
      const scheme = localStorage.getItem('mori_site_color_scheme');
      if (scheme === 'dark' || (scheme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)) document.documentElement.dataset.theme = 'dark';
    } catch {}
  </script>`;
export const sail = `<svg viewBox="0 0 44 44" width="39" height="39" fill="none" aria-hidden="true">
  <path d="M22 4C12 13 8 19 5 27l13-3L22 4Zm2 5-2 15 13 4L24 9Z" fill="currentColor"/>
  <path d="M3 31c14-9 24 7 38-2C32 46 16 28 3 35zM32 2l1.4 4.6L38 8l-4.6 1.4L32 14l-1.4-4.6L26 8l4.6-1.4L32 2Z" fill="var(--gilt)"/>
</svg>`;
const moon = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20.7 13.4A9 9 0 0 1 10.6 3.3a9 9 0 1 0 10.1 10.1Z"/><path d="M17.5 3v5M15 5.5h5"/></svg>`;
const sun = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"/></svg>`;
export function header(key, base = './') {
  const links = [['home','index.html','首页'],['downloads','downloads.html','下载中心'],['docs','docs/index.html','使用指南'],['changelog','docs/changelog.html','更新日志']];
  return `<header class="site-header">
    <div class="site-header-inner">
      <a class="site-brand" href="${base}index.html">${sail}<span>森屿酒馆</span></a>
      <nav class="site-links" id="site-menu" aria-label="主导航">
        ${links.map(([id,file,text]) => `<a href="${base}${file}"${id===key?' aria-current="page"':''}>${text}</a>`).join('\n        ')}
        <a class="nav-small" href="${base}platforms.html">所有平台</a>
      </nav>
      <div class="site-tools">
        <button class="scheme" type="button" data-theme-toggle aria-label="切换明暗主题">${moon}${sun}</button>
        <a class="git-link" href="${repository}" aria-label="GitHub 项目" target="_blank" rel="noopener"><svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 .9a11.3 11.3 0 0 0-3.6 22c.6.1.8-.2.8-.5v-2.2c-3.2.7-3.9-1.3-3.9-1.3-.5-1.3-1.2-1.6-1.2-1.6-1-.7.1-.7.1-.7 1.1 0 1.7 1.2 1.7 1.2 1 1.8 2.8 1.3 3.4 1 .1-.7.4-1.2.7-1.5-2.5-.3-5.2-1.3-5.2-5.6 0-1.2.5-2.3 1.2-3.1-.1-.3-.5-1.5.1-3.1 0 0 1-.3 3.2 1.2a11 11 0 0 1 5.8 0c2.2-1.5 3.2-1.2 3.2-1.2.6 1.6.2 2.8.1 3.1.7.8 1.2 1.9 1.2 3.1 0 4.3-2.7 5.3-5.2 5.6.4.4.8 1.1.8 2.2v2.9c0 .3.2.6.8.5A11.3 11.3 0 0 0 12 .9Z"/></svg><span>GitHub</span></a>
        <button type="button" class="menu-toggle" aria-controls="site-menu" aria-expanded="false" aria-label="打开导航"><svg aria-hidden="true" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 6h18M3 12h18M3 18h18"/></svg></button>
      </div>
    </div>
  </header>`;
}
export function footer(base='./') {
  return `<footer class="site-footer"><div><a href="${base}index.html" class="site-brand">${sail}<span>森屿酒馆</span></a>
    <nav aria-label="页脚"><a href="${base}docs/quickstart.html">快速开始</a><a href="${base}platforms.html">所有平台</a><a href="${repository}/issues">问题反馈</a><a href="${base}docs/license.txt">许可协议</a></nav>
    <p>© 千飞夏 · MoriTavern 基于 <a href="https://github.com/Sata1949/kedai">Kedai</a> 开发，森屿原创部分采用 MITNC-1.0 许可。</p>
  </div></footer>`;
}
