// UIPOL 批源码级视觉契约(2026-10-31)。与 UIP/mobileLayout 两批同一口径:
// jsdom 无布局引擎、vitest `css:false` 不加载样式,尺寸/对齐类回归无法用组件测试断言,
// 改用源码文本守住「一改就悄悄回退」的七条。`.css` 的 `?raw` 在本仓返回空串,故走 node:fs。
// 每条都对应实测数字(见 D:/kedai-bench-run/uipol-evidence/README.md),注释里保留「修前的值」,
// 因为下一轮最容易被反问的就是「原来是多少」。
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';

/** 读取相对本测试文件的源码文本(readFileSync 直接接受 file: URL)。 */
const readText = (rel: string): string => readFileSync(new URL(rel, import.meta.url), 'utf8');

const shellCss = readText('../styles/shell.css');
const panelsCss = readText('../styles/panels.css');
const contentCss = readText('../styles/content.css');
const volumeSource = readText('reader/Volume.vue');
const menuSource = readText('reader/menu.ts');

describe('UIPOL-1 对齐与规格', () => {
  it('授权只通过显式确认，脚本面板保留在工具箱', () => {
    expect(volumeSource).toContain('@click="chat.confirmScriptAuthorization"');
    expect(volumeSource).toContain('查看并授权角色卡 JS');
    expect(volumeSource).toContain('v-else-if="offerJs"');
    expect(volumeSource).toContain('interactive.value && chat.jsAuthHintVisible.value');
    expect(menuSource).toContain('extensions scriptPanel scripts');
    expect(volumeSource).not.toContain('互动视图');
  });

  it('A2:表单标签列定宽 96px 且超长走省略号(不再内容自适应)', () => {
    // 修前:min-width:72px + width:auto → 控件左缘 {542,535} 两种取值、BASE URL 折行
    const tagRule = panelsCss.match(/\.sv-inp-tag \{[^}]*\}/)?.[0] ?? '';
    expect(tagRule).toContain('flex: 0 0 96px;');
    expect(tagRule).toContain('text-overflow: ellipsis;');
    // min-width:auto 是 flex 默认值,等于 min-content,会让 nowrap 长标签顶破定宽
    expect(tagRule).toContain('min-width: 0;');
    expect(tagRule).not.toContain('min-width: 72px');
  });

  it('A2:被截断的标签逐条补了 title(长标签最集中的两处抽样)', () => {
    // 「模型与生成」页 11 个截断标签全部有 title;这里锚住最长的那条与一个中等的
    expect(readText('settings/GenParamsSection.vue')).toContain(
      'title="空转熔断窗口 / 输出去重上限"',
    );
    expect(readText('MemoryRules.vue')).toContain('title="归档写入全局世界书"');
    expect(readText('settings/GenParamsSection.vue')).toContain('title="变量状态注入位置"');
  });

  it('播放器收在菜单，移动端输入区保留底部安全区', () => {
    expect(volumeSource).not.toContain('sv-desktop-audio-btn');
    expect(menuSource).toContain('openAudioPlayerFromMenu');
    expect(readText('../App.vue')).not.toContain('class="sv-audio-toggle"');
    expect(readText('../App.vue')).not.toContain('<span>音频</span>');
    expect(readText('reader/original/style.css')).toMatch(/\.composer\{padding:[^}]*var\(--safe-bottom\)/);
  });

  it('C2:气泡内边距回到 --space-* 档(18px 不在令牌里)', () => {
    const bubbleRule = shellCss.match(/\.sv-msg-bubble \{[^}]*\}/)?.[0] ?? '';
    expect(bubbleRule).toContain('var(--space-5)');
    expect(bubbleRule).not.toMatch(/padding:[^;]*\b18px/);
  });
});

describe('UIPOL-2 布局均衡', () => {
  it('B1:消息表格整宽 + 固定列宽 + 表头分底色', () => {
    // 修前 auto 布局:气泡 588px 里表仅 228px、列宽 112/57/58
    const tableRule = contentCss.match(/\.sv-msg-bubble\.sv-msg-md table \{[^}]*\}/)?.[0] ?? '';
    expect(tableRule).toContain('width: 100%;');
    expect(tableRule).toContain('table-layout: fixed;');
    // fixed 布局下长串(URL)会溢出,必须配 anywhere
    const cellRule = contentCss.match(/\.sv-msg-bubble\.sv-msg-md th,[\s\S]*?\}/)?.[0] ?? '';
    expect(cellRule).toContain('overflow-wrap: anywhere;');
    // 表头底色从 --sv-paper(与 body 同色)改为 --sv-pink-light
    expect(contentCss).toMatch(/\.sv-msg-bubble\.sv-msg-md th \{[^}]*background: var\(--sv-pink-light\);/);
  });
});
