// UIVIS 三批源码级契约(2026-10-31,接续 uipolVisual.test.ts)。
//
// 口径与前者一致:jsdom 无布局引擎、vitest `css:false` 不加载样式,几何类回归只能用源码文本
// 守住「一改就悄悄回退」。每条都把**修前的实测值**写进注释——审计报告的每一条都带
// 「修前 → 修后」数字(见 docs/plans/UI-AUDIT-2026-10-30.md),回退时才能对照判断。
//
// 覆盖 UIVIS-2(一致性:UI-A3 / UI-B1 / UI-B2 / UI-B3)
// 与 UIVIS-3(排版治理:UI-A5 / UI-B4 / UI-C1 / UI-C2 / UI-C3)以及 UIPOL-3(B2 / C1 / C3)。
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { renderUserMarkdown } from '../markdown';

const readText = (rel: string): string => readFileSync(new URL(rel, import.meta.url), 'utf8');

const panelsCss = readText('../styles/panels.css');

describe('UIVIS-2 一致性', () => {
  it('UI-A3:用户消息走 markdown,但与助手路径有两处刻意差异(关 linkify、不剥协议块)', () => {
    // 修前:用户气泡是 `{{ }}` 纯文本,同一会话里用户写 `- a` 是字面量、助手写是 <ul><li>。
    // 安全基线不变:html 仍 false(原始标签一律转义),故用户路径不过 sanitizeHtml 白名单。
    const src = readText('../markdown.ts');
    const userBuilder = src.match(/function buildMdUser\(\)[\s\S]*?\n\}/)?.[0] ?? '';
    expect(userBuilder).toContain('html: false');
    expect(userBuilder).toContain('linkify: false');
    // 用户路径不得复用 stripProtocolBlocks(mvu 变量块是助手输出的约定)
    const userRenderer = src.match(/export function renderUserMarkdown\([\s\S]*?\n\}/)?.[0] ?? '';
    expect(userRenderer).not.toContain('stripProtocolBlocks');
    expect(userRenderer).not.toContain('stripHtmlComments');

    // 行为验证:markdown 语法生效
    expect(renderUserMarkdown('- 第一条\n- 第二条')).toContain('<li>第一条</li>');
    // 原始 HTML 被转义(不是真元素)
    const escaped = renderUserMarkdown('<img src=x onerror=alert(1)>');
    expect(escaped).not.toContain('<img');
    expect(escaped).toContain('&lt;img');
    // 关闭 linkify:裸 URL 不得被改写成 <a>
    expect(renderUserMarkdown('见 https://example.com/x')).not.toContain('<a ');

    // 模板侧:用户气泡挂 sv-msg-md 且走 v-html
    const item = readText('ChatMessageItem.vue');
    expect(item).toMatch(/sv-msg-bubble sv-msg-md sv-chat-reply"[\s\S]*?v-html="userHtml"/);
    // 缓存键必须与助手路径可分(scriptHash 位带 user-md: 前缀并随 props.scriptHash 失效，支持 placement=1 展示正则)
    expect(item).toContain('scriptHash: `user-md:${props.scriptHash}`');
  });

  it('阅读器始终保留输入、附件与参数入口，模型选择器可收窄', () => {
    const volume = readText('reader/Volume.vue');
    expect(volume).toContain('id="draft"');
    expect(volume).toContain('aria-label="添加附件"');
    expect(volume).toContain('aria-label="生成参数"');
    // 模型选择器是唯一可让位项:flex:1 1 180px + min-width:0（已独立为 ModelPicker.vue）
    const modelPicker = readText('ModelPicker.vue');
    const modelRule = modelPicker.match(/\.sv-model-select \{[\s\S]*?\n\}/)?.[0] ?? '';
    expect(modelRule).toContain('flex: 1 1 180px;');
    expect(modelRule).toContain('min-width: 0;');
    expect(modelRule).not.toContain('flex: none;');
  });
  it('UI-B3:滑块行 = grid 1fr + 88px 定宽,数字右对齐且等宽', () => {
    // 修前 flex + min-width:34px:三条滑块数值框宽度各异(0.30 / 1.00 / 32768)
    const rowRule = panelsCss.match(/\.sv-range-row \{[^}]*\}/)?.[0] ?? '';
    expect(rowRule).toContain('display: grid;');
    expect(rowRule).toContain('grid-template-columns: minmax(0, 1fr) 88px;');
    expect(rowRule).toContain('align-items: center;');
    // 数值框:等宽数字
    expect(panelsCss).toMatch(/\.sv-range-row output \{[\s\S]*?font-variant-numeric: tabular-nums;/);
    expect(panelsCss).toMatch(/\.sv-range-row \.sv-input\.inject-num \{[\s\S]*?text-align: right;/);
  });
});

describe('UIVIS-3 排版治理', () => {
  it('设置顶层导航和分类控件支持窄屏', () => {
    const mobile = readText('reader/reader.css');
    expect(mobile).toMatch(/@container stage \(max-width:690px\) \{[^@]+\.settingsShelf \.tile \{ min-height:58px/);
    expect(mobile).toMatch(/@container stage \(max-width:365px\) \{\s*\.settingsShelf \.tiles \{ grid-template-columns:repeat\(3,minmax\(0,1fr\)\)/);
    expect(readText('reader/section.css')).toContain('@media (max-width:690px)');
  });

  it('UI-B4:门禁脚本存在且已接入 check-all(基线 0,防回流)', () => {
    const script = readText('../../../tools/check-text-punct.mjs');
    // 只扫模板文本节点:必须显式排除标签内、注释、{{ }} 表达式
    expect(script).toContain('inTag');
    expect(script).toContain('inMustache');
    expect(script).toContain('blankComments');
    // 展示标签常量表是补充面(模板清零后仍会渲染成下拉文案)
    expect(script).toContain('web/src/api/labels.ts');
    expect(readText('../../../tools/check-all.ps1')).toContain(
      "Invoke-Stage 'web: text-punct'          { node tools/check-text-punct.mjs }",
    );
  });

  it('连接骨架只在实际加载期间展示，错误态可重试', () => {
    const source = readText('settings/ConnectionProfilesSection.vue');
    expect(source).toContain('<SkeletonBlock v-if="loading"');
    expect(source).toContain('aria-label="重新加载连接"');
    expect(source).toContain('暂无连接');
  });

  it('主区使用唯一阅读器，综合设置按需加载', () => {
    const app = readText('../App.vue');
    expect(app).toContain("defineAsyncComponent(() => import('./components/reader/Volume.vue'))");
    expect(app).toContain('<Volume :restoring=');
    expect(app).not.toMatch(/TaskBoard|ChatWindow|lazyMain/);
    const modals = readText('../modals.ts');
    expect(modals).not.toContain("modal('settingsOpen'");
    expect(readText('reader/Volume.vue')).toContain('v-if="sectionOpen"');
    expect(readText('SettingsModal.vue')).toContain("lazyModal(() => import('./settings/ConnectionProfilesSection.vue')");
  });

  it('UI-C3:引导页步骤标签与正文之间有显式间距', () => {
    // 窄屏到桌面均保留正文区 12px 和标题区 8px 的垂直间距，正文不再叠加默认外边距。
    expect(readText('OnboardingModal.vue')).toContain('src="./onboarding.css"');
    const ob = readText('onboarding.css');
    const tokens = readText('../styles/tokens.css');
    expect(tokens).toMatch(/--space-3: 12px;/);
    expect(tokens).toMatch(/--space-2: 8px;/);
    expect(ob).toMatch(/\.ob-body > \* \+ \* \{ margin-top: var\(--space-3\);/);
    expect(ob).toMatch(/\.ob-hero \.ob-lead \{ margin: var\(--space-2\) 0 0;/);
    expect(ob).toMatch(/\.ob-lead, \.ob-lines \{[^}]*font-size: 15px;[^}]*line-height: 1\.8;/);
    expect(ob).toMatch(/\.ob-modal button\.ob-action \{[^}]*margin-top: 16px;/);
  });

  it('共用操作键在阅读器和设置中都要加载，禁用态和焦点各自可辨', () => {
    const css = readText('../theme/actionButtons.css');
    expect(readText('../main.ts')).toContain("import './theme/actionButtons.css'");
    expect(readText('reader/frame.ts')).toContain("from '../../theme/actionButtons.css?inline'");
    expect(readText('reader/frame.ts')).toContain('${actions}');
    for (const token of ['.sv-btn', '.ms-btn', '.ext-actions', '.send', '.primary', '.outline',
      ':disabled', ':focus-visible', 'prefers-reduced-motion']) expect(css).toContain(token);
    expect(css).not.toMatch(/linear-gradient|\binset 0/);
    expect(readText('reader/section.css')).toMatch(/\.readerSave \{[^}]*position:sticky; bottom:0;/);
    expect(readText('extensions/extensionManager.css')).not.toMatch(/button\.primary\s*\{[^}]*background/);
    expect(readText('extensions/studio/studio.css')).not.toMatch(/\.ms-btn\.ms-primary\s*\{[^}]*background/);
    expect(readText('../theme/worlds/illustrated.css')).not.toMatch(/\.sv-btn\.primary[^{}]*\{[^}]*gradient/);
    expect(readText('reader/original/themes.css')).not.toMatch(/:is\(\.send,\.primary\)\{[^}]*gradient/);
  });
});

describe('UIPOL-3 视觉权重', () => {
  it('阅读器发送按钮保留禁用样式，夜色主题也能辨识不可用状态', () => {
    const volume = readText('reader/Volume.vue');
    const theme = readText('reader/original/themes.css');
    expect(volume).toMatch(/class="send" :disabled="[^"]*working[^"]*attachments\.length/);
    expect(theme).toMatch(/\.send:disabled\s*\{[^}]*cursor:\s*default/);
    const dusk = theme.match(/\[data-skin=dusk\] \.send:disabled\s*\{[^}]+\}/)?.[0] ?? '';
    expect(dusk).toContain('var(--idle)');
    expect(dusk).toContain('var(--idle-ink)');
    expect(dusk).not.toContain('dashed');
  });

  it('C1:设置标题与窄屏按钮字号至少 11px，保留最小字号令牌', () => {
    const css = readText('reader/reader.css');
    expect(css).toMatch(/\.settingGroup \{[^}]*font-size:13px/);
    expect(css).toMatch(/\.settingsShelf \.tile \{ font-size:11px/);
    expect(css).not.toMatch(/\.settingsShelf[^}]+font-size:\s*(?:\d|10)px/);
    // 令牌真值是 11px,防止有人把 --text-2xs 改小
    expect(readText('../styles/tokens.css')).toMatch(/--text-2xs: 11px;/);
  });

  it('C3:主次按钮权重 2:1(不再是 357px vs 357px 的兄弟关系)', () => {
    expect(panelsCss).toMatch(
      /\.sv-btn-row:has\(> \.sv-btn\.primary\) > \.sv-btn\.primary \{ flex: 2 1 0; \}/,
    );
    expect(panelsCss).toMatch(
      /\.sv-btn-row:has\(> \.sv-btn\.primary\) > \.sv-btn:not\(\.primary\) \{ flex: 1 1 0; \}/,
    );
  });

  it('UI-A4:设置页说明文案不再泄漏 Markdown 星号', () => {
    const src = readText('settings/ConnectionProfilesSection.vue');
    const noteMatches = [...src.matchAll(/<p class="sv-note">([\s\S]*?)<\/p>/g)];
    expect(noteMatches.length).toBeGreaterThan(0);
    for (const m of noteMatches) {
      expect(m[1]).not.toContain('**');
    }
  });
});
