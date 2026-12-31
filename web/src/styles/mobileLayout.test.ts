// 动态行为在 MobileOverhaul 和 readerCanvas 验证，这里锁定窄屏布局、触控和安全区规则。
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import library from '../components/reader/Library.vue?raw';
import volume from '../components/reader/Volume.vue?raw';
const chatMessageSource = readFileSync(new URL('../components/ChatMessageItem.css', import.meta.url), 'utf8');
import modelPickerSource from '../components/ModelPicker.vue?raw';
import chatWindowSource from '../components/ChatWindow.vue?raw';
import pages from '../components/reader/Pages.vue?raw';

/** 读取相对本测试文件的源码文本(readFileSync 直接接受 file: URL)。 */
const readText = (rel: string): string => readFileSync(new URL(rel, import.meta.url), 'utf8');
const pageCss = readText('../components/reader/reader.css');
const layout = readText('../components/reader/original/style.css');

const mobileCss = readText('./mobile.css');

describe('ANDUI 批移动端源码级布局契约', () => {
  it('ANDUI-1:模态 Sheet 底部给底导航让位(底导航 z=53 恒在弹窗上,内容区必须避开)', () => {
    // Sheet 变体组(统一拉满)内的 padding-bottom 必须叠加底导航高,否则弹窗页脚
    // (聊天记录「完成」)落在导航之下不可点/被切。
    // 用 [^}]*? 限定在本块内匹配,防止正则溜到后续 .sv-agent-panel 等同值规则上。
    expect(mobileCss).toMatch(
      /\.sv-modal-mask \.sv-modal,[^}]*?height: 100dvh;[^}]*?padding-bottom: calc\(var\(--mobile-nav-h\) \+ var\(--safe-bottom\)\);/,
    );
  });

  it('生图工作台以面板宽度分栏，桌面手机预览也从单栏开始', () => {
    const studio = readText('../components/settings/ImageGenSection.vue');
    const styles = readText('../components/settings/ImageGenStyleTab.vue');
    expect(studio).toMatch(/\.kd-ig-studio\s*\{[^}]*container:\s*image-studio\s*\/\s*inline-size/);
    expect(studio).toMatch(/\.kd-ig-engine-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\);/);
    expect(studio).toMatch(/@container image-studio \(min-width: 701px\)\s*\{\s*\.kd-ig-engine-layout\s*\{[^}]*260px/);
    expect(studio).toMatch(/\.kd-ig-tabs\s*\{[^}]*grid-template-columns:\s*repeat\(2,/);
    expect(studio).toContain('.kd-span-2 { grid-column: 1 / -1; }');
    expect(styles).toMatch(/@container image-studio \(max-width: 500px\)\s*\{[^@]*\.kd-ig-outfit-tags/);
  });

  it('侧栏和手机抽屉使用独立滚动区，安全区内的控制始终可触达', () => {
    expect(library).toContain('class="sideScroll"');
    expect(layout).toContain('.sideScroll{overflow:auto;flex:1');
    expect(pageCss).toContain('padding-bottom:var(--safe-bottom)');
    expect(pageCss).toContain('aside,.drawer.page-side { padding-left:var(--safe-left) }');
  });

  it('ANDUI-3:数据行/按钮行的按钮不被窄屏压缩(不再逐字竖排、不再折行)', () => {
    expect(mobileCss).toMatch(
      /\.sv-data-row > \.sv-btn:not\(\.sv-btn-fill\) \{\s*flex: 0 0 auto;\s*white-space: nowrap;\s*\}/,
    );
    expect(mobileCss).toMatch(/\.sv-btn-row \{ flex-wrap: wrap; \}/);
    expect(mobileCss).toMatch(/\.sv-btn-row > \.sv-btn \{ white-space: nowrap; \}/);
  });

  it('角色和会话按批加载，窄屏抽屉正文可独立滚动', () => {
    expect(library).toContain(':count="characters.length"');
    expect(library).toContain(':count="recent.length"');
    expect(layout).toContain('.drawerBody{padding:18px 21px 28px;overflow:auto;overscroll-behavior:contain}');
    expect(pages).toContain('matchingSessions.slice(0, limit)');
  });

  it('ANDUI-5:会话/条目行窄屏竖排(标题不再被压成 0 宽、标签不再压按钮)', () => {
    expect(mobileCss).toMatch(
      /\.sv-modal-mask \.sv-wb-row \{\s*flex-direction: column;\s*align-items: stretch;\s*\}/,
    );
  });

  it('窄屏生成诊断的遮罩和面板处于同一层，正文画布同时禁用', () => {
    expect(volume).toContain("'sv-modal-mask readerSectionMask': tracing");
    expect(volume).toContain('class="readerSection" data-section="diagnostics"');
    expect(volume).toContain('@click.self="store.collapseAgentPanel(); close()"');
    expect(volume).toContain(':inert="covered || traceOverlay"');
    expect(volume).toContain(':inert="canvasBlocked"');
  });

  it('普通正文和卡片正文都允许长内容换行，卡片不会盖住输入框', () => {
    expect(pageCss).toContain('#stream .prose { overflow-wrap:anywhere; }');
    expect(pageCss).toContain('.readerMarkdown pre,.readerMarkdown table { display:block; overflow:auto; max-width:100%; }');
    expect(volume).toContain('.reader-canvas { position:absolute; display:flex; overflow:hidden; min-width:0; min-height:0;');
  });

  it('移动端普通台词不套框，HTML 内容仍有独立容器，发送键保持内联不压图标且顶栏穿透状态栏', () => {
    expect(chatMessageSource).toMatch(/\.sv-msg\.assistant \.sv-chat-prose \{[^}]*?border: 0;/);
    expect(chatMessageSource).toMatch(
      /@media \(max-width: 767px\) \{[\s\S]*?\.sv-msg\.assistant \.sv-msg-html \{[^}]*?border-width: var\(--bw-thin\);/,
    );
    expect(layout).toContain('.send{margin-left:auto;min-height:36px');
    expect(volume).toContain('class="composeBottom"');
    expect(volume).toContain('aria-label="生成参数"');
    expect(volume).toContain('aria-label="添加附件"');
    expect(pageCss).toContain('#chat > header, aside > .sideTop { padding-top:var(--safe-top) }');
  });

  it('2026-11-06 触屏操作行不挤气泡:用户消息换行 + 按钮 44px 横向命中区', () => {
    // hover:none 时整行可见。正文、署名和操作各占一行，不能回到并列抢宽。
    expect(chatMessageSource).toMatch(/\.sv-msg\.user \{[^}]*?flex-direction: column;/);
    expect(chatMessageSource).toMatch(/\.sv-msg-actions \{[^}]*?flex-wrap: wrap;/);
    expect(chatMessageSource).toMatch(/\.sv-msg\.user \.sv-msg-actions \{ justify-content: flex-end; \}/);
    expect(chatMessageSource).toMatch(
      /\.sv-msg \.sv-msg-action \{[^}]*?min-width: 44px;[^}]*?white-space: nowrap;/,
    );
  });

  it('移动端会话题名让出头像槽位，可折行而不挤消息计数；输入区保持紧凑', () => {
    expect(chatWindowSource).toMatch(/\.sv-chat-masthead \{[^}]*?grid-template-columns: minmax\(0, 1fr\) auto;/);
    expect(chatWindowSource).toMatch(/padding-inline-start: calc\(var\(--chat-avatar-size\) \+ var\(--chat-avatar-gap\)\);/);
    expect(chatWindowSource).toMatch(/\.sv-chat-masthead-title \{[^}]*?overflow-wrap: anywhere;/);
    // 初始两行空高改为窄屏一行;自定义模型选择器保持紧凑 30px
    expect(volume).toContain('rows="1" aria-label="输入消息"');
    expect(modelPickerSource).toMatch(/\.sv-model-select \{[^}]*?height: 30px;[^}]*?min-height: 30px;/);
  });

  it('小屏封面收紧，空会话有选择或导入角色的操作入口', () => {
    expect(layout).toContain('.cover{height:clamp(110px,17vh,140px)');
    expect(volume).toContain('aria-label="角色库和会话"');
    expect(chatWindowSource).toContain("emit('open', 'import')");
  });

  it('移动端会话、正文、快捷操作和输入栏共用单一阅读器', () => {
    expect(volume).toContain('aria-label="切换会话"');
    expect(volume).toContain('aria-label="更多会话操作"');
    expect(volume).toContain('aria-label="酒馆工具箱"');
    expect(pages).toContain('class="row sess"');
    expect(layout).toContain('@container stage (max-width:690px)');
    expect(pageCss).toContain('.cardTools button { flex:none; min-height:36px; white-space:nowrap; }');
  });
});
