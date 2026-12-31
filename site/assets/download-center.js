// 下载中心与全部平台共用一份发布记录。仅展示稳定版。
(function () {
  'use strict';

  const systems = {
    windows: {
      title: 'Windows', icon: 'M3 5l8-1v7H3zm10-1.3L21 2.5V11h-8zM3 13h8v7l-8-1zm10 0h8v8.5l-8-1.2z',
      files: [['winPortable', 'win-portable', 'x64 便携版 · ZIP'], ['winSetup', 'win-setup', 'x64 安装版 · EXE'], ['winMsi', 'win-msi', 'x64 安装版 · MSI']],
      hint: '将便携包完整解压到新目录，运行 MoriTavern.exe。需要 WebView2 运行时。'
    },
    macos: {
      title: 'macOS', icon: 'M3 4h18v13H3zM12 17v3m-4 0h8M3 14h18',
      files: [['macArm', 'mac-arm', 'Apple Silicon · ARM64 DMG'], ['macX64', 'mac-x64', 'Intel · x64 DMG']],
      hint: '适用于 macOS 12 及以上。在「关于本机」中查看芯片，M 系列选 Apple Silicon，Intel 选 x64。打开 DMG 后将应用拖入「应用程序」。'
    },
    linux: {
      title: 'Linux', icon: 'M3 4h18v16H3zM7 9l3 3-3 3m6 0h4',
      files: [['linuxAppImage', 'lin-appimage', 'x86_64 · AppImage'], ['linuxDeb', 'lin-deb', 'Debian / Ubuntu · DEB'], ['linuxRpm', 'lin-rpm', 'Fedora / RHEL · RPM']],
      hint: '适用于 x86_64。AppImage 无需安装，赋予执行权限后打开。Debian 和 Fedora 系列也可选择对应的原生包。'
    },
    android: {
      title: 'Android', icon: 'M3 16a9 9 0 0 1 18 0zM7 8 5 5m12 3 2-3M8 12v.5m8-.5v.5M4 19h16',
      files: [['apk', 'apk', 'ARM64 · APK']],
      hint: '适用于 Android 11 及以上的 arm64-v8a 设备。下载后用系统文件管理器打开 APK，按提示安装。升级请保留原应用，卸载前务必导出资料。'
    },
    ios: {
      title: 'iOS', icon: 'M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm3 3h2m-2 14h2',
      files: [['ios', 'ios', 'Beta · IPA']],
      hint: 'iOS 14 及以上。IPA 需要自行签名，可根据系统版本使用 SideStore、AltStore 或 TrollStore 安装。'
    },
    ohos: {
      title: '鸿蒙', icon: 'M4 10a8 8 0 1 0 16 0 8 8 0 1 0-16 0zm3 11h10',
      files: [['ohos', 'ohos', 'HarmonyOS NEXT · HAP']],
      hint: 'HarmonyOS NEXT（API 12 及以上）的 HAP需要自行签名。核对来源后，可用 Auto-Installer 或小白调试助手安装。'
    }
  };
  const names = Object.keys(systems);
  const byId = id => document.getElementById(id);
  const esc = text => String(text).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const svg = path => `<svg viewBox="0 0 24 24" aria-hidden="true" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="${path}"/></svg>`;
  const osIcon = os => svg(systems[os].icon);
  const arrow = svg('M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5');
  const copy = svg('M9 8h11v13H9zM15 5V3H4v13h2');
  const copyButton = (value, label, id) =>
    `<button type="button" id="${id}" class="dc-copy" data-clipboard="${esc(value)}" aria-label="${esc(label)}">${copy}<span>复制</span></button>`;

  function checks(asset, prefix) {
    const entries = [asset];
    const diff = asset.backup && asset.backup.sha !== asset.sha;
    if (diff) entries.push(asset.backup);
    if (!entries.some(a => window.MoriDownloads.isHexSha(a.sha))) return '';
    const rows = entries.map((file, index) => {
      const label = diff ? file.source : asset.backup ? '国内镜像与 GitHub' : file.source;
      if (!window.MoriDownloads.isHexSha(file.sha)) return `<div>${label} 暂无校验值</div>`;
      return `<div class="dc-sha"><span>${label}</span><code>${esc(file.sha)}</code>
        ${copyButton(file.sha, '复制' + label + ' SHA-256', prefix + (index ? '-backup-sha' : '-sha'))}</div>`;
    }).join('');
    return `<details class="dc-details"><summary>SHA-256 校验</summary>${rows}</details>`;
  }

  function fileRow([key, id, format], bundle, primary) {
    const file = bundle[key];
    const mirror = file.source === 'Huyasi OTA';
    const prefix = 'row-' + id;
    const alternate = file.backup;
    const diff = alternate && alternate.sha && file.sha && alternate.sha !== file.sha;
    const backup = alternate ? `<a class="dc-backup" href="${esc(alternate.url)}">${diff ? 'GitHub 下载 · ' + esc(alternate.size) : 'GitHub 备用下载'}</a>` : '';
    return `<div class="dc-file" id="${prefix}">
      <div class="dc-file-info">
        <h3>${format}</h3>
        <p class="dc-filename" id="${prefix}-name">${esc(file.name)}</p>
        <p class="dc-meta"><span id="${prefix}-size">${esc(file.size)}</span><span>${esc(file.time)}</span><a href="${esc(file.ghUrl)}" target="_blank" rel="noopener">发布说明</a></p>
      </div>
      <div class="dc-actions">
        <a id="${primary ? 'dl-main-btn' : prefix + '-dl'}" class="dc-primary" href="${esc(file.url)}">${arrow}${diff ? 'Huyasi OTA 下载' : mirror ? '国内镜像下载' : 'GitHub 下载'}</a>
        ${backup}
      </div>
      ${diff ? '<p class="dc-notice">两处同名文件的内容不同。请按来源分别核对 SHA-256，无法确认时先暂停安装。</p>' : ''}
      ${checks(file, prefix)}
    </div>`;
  }

  function mount() {
    const MD = window.MoriDownloads;
    const state = MD.createInitialState();
    const root = document.querySelector('.dc-page');
    const all = Boolean(byId('pf-tabs-root'));
    const switcher = byId(all ? 'pf-back-link' : 'dl-platforms-link');
    const selector = root.querySelector('.dc-systems');
    const events = new AbortController();
    const listen = (target, event, callback) => target.addEventListener(event, callback, { signal: events.signal });
    const choose = () => {
      const param = new URLSearchParams(location.search).get('os') || location.hash.slice(1);
      const os = param.toLowerCase().replace(/^pf-tab-/, '');
      return names.includes(os) ? os : state.os;
    };
    let current = choose();
    const rendered = new WeakMap();
    const page = (name, os) => './' + name + '.html?os=' + os;

    if (all) {
      selector.innerHTML = names.map(os => `<button type="button" role="tab" id="pf-tab-${os}" data-os="${os}" aria-controls="pf-panel-${os}">${osIcon(os)}${systems[os].title}</button>`).join('');
      byId('dc-panels').innerHTML = names.map(os => `<section role="tabpanel" tabindex="0" id="pf-panel-${os}" aria-labelledby="pf-tab-${os}" hidden></section>`).join('');
    }
    function render() {
      if (events.signal.aborted) return;
      const bundle = state.stable;
      const system = systems[current];
      const files = system.files.filter(([key]) => bundle[key]);
      const active = files.length && bundle[files[0][0]];
      const available = Boolean(active);
      const version = Array.from(new Set(files.map(([key]) => bundle[key].ver)));
      const versions = version.length === 1 ? ' <span>' + esc(active.ver) + '</span>' : '';
      const osName = system.title;
      const description = current === state.os ? '当前设备' : '已选平台';
      const panel = byId(all ? 'pf-panel-' + current : 'dc-recommendation');
      switcher.href = page(all ? 'downloads' : 'platforms', current);
      if (all) {
        selector.querySelectorAll('button').forEach(tab => {
          const match = tab.dataset.os === current;
          tab.setAttribute('aria-selected', String(match));
          tab.tabIndex = match ? 0 : -1;
          byId(tab.getAttribute('aria-controls')).hidden = !match;
        });
      } else {
        selector.innerHTML = names.filter(os => os !== current).map(os =>
          `<a href="${esc(page('platforms', os))}">${osIcon(os)}${systems[os].title}</a>`).join('');
      }

      const more = !all && files.length > 1 ?
        `<a class="dc-more" href="${esc(page('platforms', current))}">查看其他格式与架构</a>` : '';
      const empty = `<p class="dc-empty">此平台暂无可用的稳定版安装包。 <a href="${MD.RELEASES_PAGE}" target="_blank" rel="noopener">查看 GitHub 发布记录</a></p>`;
      const appImage = current === 'linux' && bundle.linuxAppImage?.name;
      const command = /^MoriTavern-[a-zA-Z0-9_.-]+\.AppImage$/.test(appImage) ? `chmod +x "${appImage}" && ./"${appImage}"` : '';
      const installer = command ?
        `<div class="dc-command"><code id="cmd-linux-appimage">${esc(command)}</code>${copyButton(command, '复制 AppImage 启动命令', 'dc-cmd-' + current)}</div>` : '';
      const hint = current === 'ohos' ? ` HarmonyOS 4.x 请<a id="pf-jump-android" href="${esc(page('platforms', 'android'))}">选择 Android APK</a>。` : '';
      const content = `
        <div class="dc-system-head">
          <h2>${osIcon(current)}${osName}${versions}</h2>
          <span class="dc-detect">${description}</span>
        </div>
        ${available ? (all ? files : files.slice(0, 1)).map(row => fileRow(row, bundle, !all)).join('') : empty}
        ${more}
        <div class="dc-guide"><h3>安装说明</h3><p>${system.hint}${hint}</p>${installer}</div>`;
      // 异步发布记录到达时，保留正在查看的校验栏和键盘焦点。
      if (rendered.get(panel) !== content) {
        const open = Array.from(panel.querySelectorAll('details[open]'), el => el.parentElement.id);
        const focus = panel.contains(document.activeElement) ? document.activeElement.id : null;
        panel.innerHTML = content;
        rendered.set(panel, content);
        for (const id of open) {
          const detail = byId(id)?.querySelector('details');
          if (detail) detail.open = true;
        }
        if (focus) byId(focus)?.focus({ preventScroll: true });
      }
    }

    function select(os, focus) {
      current = os;
      const url = new URL(location.href);
      url.searchParams.set('os', os);
      url.hash = '';
      history.replaceState(null, '', url);
      render();
      if (focus) byId('pf-tab-' + os).focus();
    }

    listen(root, 'click', async event => {
      const button = event.target.closest('button');
      if (button?.dataset.os) {
        select(button.dataset.os, false);
      } else if (all && event.target.closest('#pf-jump-android')) {
        event.preventDefault();
        select('android', true);
      } else if (button?.dataset.clipboard) {
        const label = button.querySelector('span');
        try {
          await window.MoriSite.copyText(button.dataset.clipboard);
          label.textContent = '已复制';
        } catch (_) {
          label.textContent = '请手动复制';
        }
        setTimeout(() => { label.textContent = '复制'; }, 2000);
      }
    });
    if (all) listen(selector, 'keydown', event => {
      const index = names.indexOf(current);
      const pos = { ArrowRight: index + 1, ArrowLeft: index - 1, Home: 0, End: names.length - 1 }[event.key];
      if (typeof pos !== 'number') return;
      event.preventDefault();
      select(names[(pos + names.length) % names.length], true);
    });
    listen(window, 'hashchange', () => { current = choose(); render(); });
    render();
    MD.hydrate(state, render);
    return () => events.abort();
  }
  window.MoriDownloadCenter = { mount };
})();
