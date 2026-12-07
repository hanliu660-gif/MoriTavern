// 角色快捷卡匣的源码级视觉契约（原 UIFIX-8 迁至 MoriTavern 实体空态组件 ChatEmptyStage.vue）。
//
// 为什么用源码文本而不是渲染断言：jsdom 无布局引擎、vitest 也不加载 scoped 样式
// （同 sidebarTaskLayout.test.ts 的口径），用源码契约钉住卡匣布局、选中高亮与响应式规则，
// 防止后续微调把空态角色列表悄悄改坏。
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';

const chatEmptyStage = readFileSync(new URL('./ChatEmptyStage.vue', import.meta.url), 'utf8');

describe('MoriTavern 角色快捷卡匣契约（ChatEmptyStage）', () => {
  it('展示角色计数比例（quickStartCharacters / characters）与网格布局', () => {
    expect(chatEmptyStage).toContain('{{ quickStartCharacters.length }} / {{ characters.length }}');
    expect(chatEmptyStage).toMatch(/\.mori-cast-grid \{[^}]*display: grid;/);
  });

  it('角色项采用头像 + 名称 + 简介单行截断结构', () => {
    expect(chatEmptyStage).toContain('class="sv-avatar small char"');
    expect(chatEmptyStage).toMatch(/\.mori-cast-name \{[^}]*font-size: var\(--text-sm\);[^}]*font-weight: 800;/);
    expect(chatEmptyStage).toMatch(/\.mori-cast-desc \{[^}]*text-overflow: ellipsis;[^}]*white-space: nowrap;/);
  });

  it('悬停与选中态高亮边框与浅粉底，不动头像 color', () => {
    expect(chatEmptyStage).toMatch(
      /\.mori-cast-item:hover,\s*\n\s*\.mori-cast-item\.active \{[^}]*border-color: var\(--sv-pink-deep\);[^}]*background: var\(--sv-pink-light\);/,
    );
    expect(chatEmptyStage).not.toMatch(/\.mori-cast-item\.active \.sv-avatar\.char \{[^}]*color:/);
  });

  it('三联 Bento 仪表卡在窄屏下折为单列，移动端缩小封面避免挤压', () => {
    expect(chatEmptyStage).toMatch(/@media \(max-width: 900px\) \{\s*\.mori-bento \{ grid-template-columns: 1fr; \}/);
    expect(chatEmptyStage).toMatch(
      /@media \(max-width: 767px\) \{[\s\S]*?\.mori-cover \{ width: 72px; height: 84px;/,
    );
  });
});
