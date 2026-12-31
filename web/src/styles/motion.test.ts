// UIP-9 动效词汇源码契约(2026-10-02)。jsdom 无布局/动画引擎、vitest `css:false` 不加载样式,
// 动效类回归只能靠源码文本守住「唯一 keyframes / 词汇收口 / reduced-motion 补齐」这几条
// 一改就悄悄回退的规则。`.css` 的 `?raw` 在本仓返回空串(见 sidebarTaskLayout.test.ts 顶部),
// 故 .css 一律走 node:fs 读取,`.vue` 用 `?raw`。
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import readerSectionSource from '../components/reader/ReaderSection.vue?raw';
import memoryPanelSource from '../components/MemoryPanel.vue?raw';
import skeletonBlockSource from '../components/SkeletonBlock.vue?raw';
import splashScreenSource from '../components/SplashScreen.vue?raw';
import hubSessionsSource from '../components/character-hub/CharacterStatsTab.vue?raw';
import chatWindowSource from '../components/ChatWindow.vue?raw';
import appSource from '../App.vue?raw';

/** 读取相对本测试文件的源码文本(readFileSync 直接接受 file: URL)。 */
const readText = (rel: string): string => readFileSync(new URL(rel, import.meta.url), 'utf8');

const tokensCss = readText('tokens.css');
const baseCss = readText('base.css');
const shellCss = readText('shell.css');
const panelsCss = readText('panels.css');
const contentCss = readText('content.css');
const diagnosticsCss = readText('diagnostics.css');
const mobileCss = readText('mobile.css');

/** 行级过滤:含关键词但不含 var() 引用(用于「无裸值」类断言)。 */
const linesWithBare = (text: string, keyword: string): string[] =>
  text
    .split('\n')
    .filter((l) => l.includes(keyword) && !l.includes(`var(--${keyword})`));

describe('UIP-9 动效词汇源码契约', () => {
  it('UIP-9a:入场动画唯一来源是 content.css 的 @keyframes sv-list-in,旧三条已清除', () => {
    expect(contentCss).toContain('@keyframes sv-list-in');
    for (const css of [diagnosticsCss, shellCss, panelsCss, baseCss, mobileCss]) {
      expect(css).not.toContain('@keyframes sv-list-in');
      expect(css).not.toContain('@keyframes sv-msg-in');
      expect(css).not.toContain('@keyframes hub-sub-in');
      expect(css).not.toContain('@keyframes memory-row-in');
    }
    expect(readerSectionSource).not.toContain('@keyframes hub-sub-in');
    expect(memoryPanelSource).not.toContain('@keyframes memory-row-in');
  });

  it('UIP-9a:六类消费者都改挂唯一 sv-list-in(最新消息/回执条/面板 tab/生成时间线/设置二级项/记忆行)', () => {
    // 仅最新楼层(.sv-msg-enter)播入场动画，消除虚拟滚动高速滑动时的老消息重播闪烁
    expect(shellCss).toMatch(/\.sv-msg\.sv-msg-enter \{[^}]*animation: sv-list-in /);
    expect(panelsCss).toMatch(/\.sv-feedback \{[^}]*animation: sv-list-in /);
    expect(panelsCss).toMatch(
      /\.sv-agent-tab,\s*\n\.sv-calltrace-tab \{[^}]*animation: sv-list-in /,
    );
    expect(diagnosticsCss).toMatch(/\.sv-timeline-item \{ animation: sv-list-in /);
    expect(readerSectionSource).toContain("turn.value = 'step-next'");
    expect(readerSectionSource).toContain("turn.value = 'step-prev'");
    expect(memoryPanelSource).toContain('animation: sv-list-in var(--dur-normal) var(--ease-out) backwards;');
  });

  it('UIP-9b:scale 脉冲共用 sv-pulse-scale(时间线/空态呼吸),旧名 sv-tl-pulse 已无', () => {
    expect(diagnosticsCss).toContain('@keyframes sv-pulse-scale');
    expect(diagnosticsCss).not.toContain('sv-tl-pulse');
    expect(shellCss).toMatch(/\.sv-empty-geo \.sq\.deep \{[^}]*animation: sv-pulse-scale /);
  });

  it('UIP-9c:--transition-* 兼容别名已删除且全仓无引用,--ease-in-out 已建', () => {
    expect(tokensCss).toContain('--ease-in-out: ease-in-out;');
    // 断言的是「定义已删」——注释里提到旧别名名不算引用
    expect(tokensCss).not.toMatch(/^\s*--transition-(fast|normal):/m);
    for (const text of [tokensCss, baseCss, shellCss, panelsCss, contentCss, diagnosticsCss, mobileCss, readerSectionSource, memoryPanelSource, appSource]) {
      expect(text).not.toContain('var(--transition-');
    }
    // 全局域不得再有裸 ease-in-out(tokens.css 的定义行除外)
    for (const [name, css] of [
      ['base.css', baseCss],
      ['shell.css', shellCss],
      ['panels.css', panelsCss],
      ['content.css', contentCss],
      ['diagnostics.css', diagnosticsCss],
      ['mobile.css', mobileCss],
    ] as const) {
      expect(linesWithBare(css, 'ease-in-out'), `${name} 残留裸 ease-in-out`).toEqual([]);
    }
  });

  it('UIP-9d:reduced-motion 兜底补 delay 归零(stagger 不再延迟出现)', () => {
    expect(contentCss).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{[\s\S]*animation-delay: 0\.01ms !important;[\s\S]*transition-delay: 0\.01ms !important;[\s\S]*\}/,
    );
  });

  it('阅读器抽屉与弹窗复用过渡，主入口没有退役的顶层模式切换', () => {
    const reader = readText('../components/reader/Volume.vue');
    expect(reader).toContain('<Transition name="reader-drawer"');
    expect(reader).toContain('<Transition name="sv-modal"');
    expect(contentCss).toContain('.sv-pop-enter-active');
    expect(appSource).toContain('name="sv-pop"');
    expect(appSource).not.toMatch(/sv-mode-forward|sv-mode-back/);
  });

  it('UIP-13:骨架脉冲唯一名与令牌化,且不引渐变(构成主义约束)', () => {
    expect(skeletonBlockSource).toContain('@keyframes sv-skeleton-pulse');
    expect(skeletonBlockSource).toMatch(
      /animation: sv-skeleton-pulse var\(--dur-pulse\) var\(--ease-in-out\)/,
    );
    // 构成主义硬边体系:骨架只允许纯透明度呼吸,禁止 shimmer 扫光类渐变
    expect(skeletonBlockSource).not.toMatch(/gradient/i);
  });

  it('UIP-14:splash 逐字延迟令牌化(JS 只传序号)+ 分区标题稳定渲染', () => {
    expect(readerSectionSource).toContain('<h2><Icon :name="item.icon" />{{ item.label }}</h2>');
    // 启动逐字:全仓最后一处 JS 裸时长收编——JS 侧只传 --i,延迟由 scoped CSS 令牌 calc 求值
    expect(splashScreenSource).toContain("'--i': i");
    expect(splashScreenSource).not.toContain('animationDelay');
    // 旧写法为模板串 `${0.3 + i * 0.08}s`(注释里保留数值说明不算引用)
    expect(splashScreenSource).not.toMatch(/\$\{0\.3/);
    expect(splashScreenSource).toMatch(
      /animation-delay: calc\(var\(--dur-slower\) \+ var\(--stagger-step\) \* 2 \* var\(--i, 0\)\);/,
    );
    // 2026-12-05 方案 D:模态头与 Agent 面板头改为柔和分层表面(--sv-surface-elevated),
    // 不再使用黑条头,故全局统一走高可读主题强调焦点环(--sv-pink-deep)。
    expect(baseCss).toContain(':focus-visible');
    expect(baseCss).toContain('outline: 2px solid var(--sv-pink-deep);');
  });

  it('UIP-15:退场/重排过渡 sv-list 唯一来源;试点两处均在非虚拟列表', () => {
    expect(contentCss).toMatch(/\.sv-list-enter-active,\s*\n\.sv-list-leave-active \{/);
    expect(contentCss).toMatch(/\.sv-list-move \{[^}]*transition: transform var\(--dur-normal\) var\(--ease-out\);/);
    expect(memoryPanelSource).toContain('name="sv-list"');
    expect(hubSessionsSource).toContain('name="sv-list"');
    // 列表有内容时静默刷新(骨架只在无内容时占位),否则刷新会卸载 TransitionGroup 丢了退场
    expect(hubSessionsSource).toContain('(loading || busy) && !sessions.length');
    // 退场行钉位:flex 容器里 absolute 静态位置会跑到顶端,须在 before-leave 里量取 offset 钉住
    for (const src of [memoryPanelSource, hubSessionsSource]) {
      expect(src).toContain('@before-leave="pinLeavingRow"');
      expect(src).toContain("e.style.position = 'absolute'");
    }
    // 行自带 transition 与 sv-list-* 类同特异性(scoped 后注入会覆盖类)——
    // 记忆行须把 opacity/transform 并入自身 transition,退场/重排才生效
    expect(memoryPanelSource).toMatch(/opacity var\(--dur-normal\) var\(--ease-standard\)/);
    expect(memoryPanelSource).toMatch(/transform var\(--dur-normal\) var\(--ease-out\)/);
    // 入场动画播完置 settled(animation:none)——否则 move 检测判 type=animation 跳过、位移还重播动画
    expect(memoryPanelSource).toContain('memory-row-settled');
    expect(memoryPanelSource).toContain('@animationend="onRowSettled(row, $event)"');
    // 容器须为定位上下文(memory-list 在 scoped 内;sv-datalist 在全局域原位加段、不增行数)
    expect(memoryPanelSource).toMatch(/\.memory-list \{[\s\S]*?position: relative;/);
    expect(panelsCss).toContain('.sv-datalist { display: flex; flex-direction: column; gap: var(--space-2-5); position: relative; }');
    // 消息流是虚拟滚动列表,明示不试点
    expect(chatWindowSource).not.toContain('TransitionGroup');
  });

  it('UIP-12 焦点样式消费点:指针模态下收窄 select 焦点,且只收窄 select', () => {
    // 消费 web/src/inputModality.ts 写入的 html[data-input-mode];JS 侧见 inputModality.test.ts
    expect(panelsCss).toMatch(
      /html\[data-input-mode='pointer'\] \.sv-select:focus \{[^}]*box-shadow: none;[^}]*\}/,
    );
    // 文本框与「无标记/键盘」路径维持原焦样式(不得被本批改动;打字反馈保留,UIP-7 口径)
    expect(panelsCss).toMatch(
      /\.sv-input:focus, \.sv-select:focus \{[^}]*box-shadow: var\(--shadow-pink-strong\);[^}]*\}/,
    );
  });
});

it('遮罩只淡入淡出，位移交给面板；独立选择器和会话列表也有各自的落点', () => {
  const rules = [...contentCss.matchAll(/([^{}]+)\{([^{}]+)\}/g)];
  const masks = rules.filter(([, selector]) => /\.sv-sheet-(?:enter-from|leave-to)\s*$/.test(selector));
  expect(masks).toHaveLength(1);
  expect(masks[0][2]).not.toContain('transform');
  expect(contentCss).toContain('.sv-sess-sheet');
  expect(contentCss).toMatch(/@media \(prefers-reduced-motion: reduce\) \{[\s\S]*transition-property: none/);
  expect(contentCss).toContain('.sv-mp-sheet');
  expect(contentCss).toContain('.sv-gs-sheet');
  expect(readText('../components/reader/Volume.vue')).toContain("'reader-inline' : 'sv-sheet'");
});
