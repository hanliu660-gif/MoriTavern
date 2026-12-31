import { paletteId } from '../theme';
// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { readFileSync } from 'node:fs';
import { settingsHarness } from './reader/settingsHarness.test-helpers';

vi.mock('../api', async (original) => ({
  ...await original<typeof import('../api')>(),
  listSlashCommands: vi.fn().mockResolvedValue([]),
  listQuickReplies: vi.fn().mockResolvedValue([]),
}));
vi.mock('../api/health', () => ({ health: vi.fn().mockResolvedValue({ ok: true }) }));
vi.mock('./SettingsModal.vue', () => ({ default: { template: '<div>设置内容</div>' } }));
const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
enableAutoUnmount(afterEach);
beforeEach(() => {
  paletteId.value = 'dusk'; localStorage.clear(); setActivePinia(createPinia()); });
afterEach(() => vi.restoreAllMocks());

describe('UIREFINE 视觉层级与入口', () => {
  it('正文页眉只显示会话，不重复顶栏角色和输入区模型', () => {
    const source = read('./ChatWindow.vue');
    const start = source.indexOf('<div v-else-if="!illustrated" class="sv-chat-masthead">');
    const end = source.indexOf('<RowGroup', start);
    expect(start).toBeGreaterThanOrEqual(0);
    expect(end).toBeGreaterThan(start);
    const header = source.slice(start, end);
    expect(header).toContain('{{ messages.length }} 条消息');
    expect(header).toContain('<h2 class="sv-chat-masthead-title"><TitleText :text="currentSessionTitle" /></h2>');
    expect(header).not.toContain('truncate');
    expect(header).not.toContain('currentCharacterName');
    expect(header).not.toContain('{{ model');

  });

  it('阅读页同时提供会话切换、模型、附件、快捷栏与发送', () => {
    const app = read('../App.vue');
    const reader = read('./reader/Volume.vue');
    expect(app).not.toMatch(/sv-mobile-nav|TaskBoard|ChatTopbar/);
    expect(reader).toContain('aria-label="角色库和会话"');
    expect(reader).toContain('aria-label="切换会话"');
    const composer = reader.slice(reader.indexOf('<div class="composer"'));
    for (const marker of ['quickBar.runtimeActions', 'aria-label="切换模型"', 'aria-label="添加附件"', 'aria-label="输入消息"', 'input.send()']) {
      expect(composer).toContain(marker);
    }
  });

  it('通过分组依次进入数据和扩展时标题及内容一致', async () => {
    const { index, section, items } = settingsHarness();
    const catalog = index();
    expect(catalog.get('.settingGroup').text()).toBe('模型与生成');
    for (const [group, id] of [['数据与记忆', 'data'], ['扩展与工具', 'extensions']] as const) {
      const shelf = catalog.findAll('.settingsShelf').find(s => s.get('h3').text() === group)!;
      await shelf.get('[data-entry="' + id + '"]').trigger('click');
      expect(catalog.emitted('open')?.at(-1)).toEqual([id]);
      items[id].run();
      const view=section();
      expect(view.get('h2').text()).toBe(items[id].label);
      expect(view.get('.readerSection').attributes('data-section')).toBe(id);
      await view.get('[aria-label=关闭]').trigger('click');
      view.unmount();
    }
  });
});
