import { runInNewContext } from 'node:vm';
import { expect, it, vi } from 'vitest';
import type { ButtonSpec, PanelSpec, PluginEvent, PluginManifest, StoryMessage, ThemeSpec } from '../contract';
import { officialExamples } from './index';
import { exampleCatalog } from './catalog';
import { loadPaper } from './paper';
import { loadJournal } from './journal';
import { example, metadata } from './source';

function source(id: string) {
  const example = officialExamples().find(entry => entry.id === id);
  if (!example) throw new Error('未找到内置示例');
  const read = (path: string) => example.files.find(file => file.path === path)?.text ?? '';
  return { ...example, read, manifest: JSON.parse(read('manifest.json')) as PluginManifest };
}

function journalHarness() {
  const script = source('mori.journal').read('main.js');
  const storage = new Map<string, unknown>();
  const variables = new Map<string, unknown>();
  return {
    storage, variables,
    run(session: string | null, messages: StoryMessage[], event: PluginEvent) {
      const handlers = new Map<string, (event: PluginEvent) => void>();
      const panels = new Map<string, PanelSpec>();
      const dialogs: PanelSpec[] = [];
      const shortcuts = new Map<string, ButtonSpec>();
      const mori = {
        events: { on: (type: string, callback: (e: PluginEvent) => void) => handlers.set(type, callback) },
        chat: {
          current: () => session ? { id: session, title: '同名会话' } : null,
          messages: (limit = 24) => messages.slice(-limit),
        },
        variables: { getLocal: (key: string) => variables.get(key), setLocal: (key: string, value: unknown) => variables.set(key, value) },
        storage: { get: (key: string) => storage.get(key), set: (key: string, value: unknown) => storage.set(key, value) },
        ui: {
          panel: (p: PanelSpec) => panels.set(p.id, p),
          shortcut: (b: ButtonSpec) => shortcuts.set(b.id, b),
          dialog: (p: PanelSpec) => dialogs.push(p), toast: vi.fn(),
        },
      };
      // 这里仅装载代码库内置文件，按 SDK 每轮重建，测试不会运行导入的包。
      runInNewContext(script, { mori }, { timeout: 500 });
      handlers.get(event.type)?.(event);
      return { panel: [...panels.values()][0], dialogs, shortcuts, handlers };
    },
  };
}

it('每次读取示例都返回独立草稿，并且清单与可编辑目录一致', () => {
  const list = officialExamples();
  expect(list.map(item => item.id)).toEqual(['mori.paper', 'mori.journal']);
  for (const item of list) {
    const { manifest, read } = source(item.id);
    expect(manifest.id).toBe(item.id);
    expect(manifest.name).toBe(item.name);
    expect(manifest.entry).toBe('main.js');
    expect(read('README.md')).toContain(item.name);
    expect(read('main.js')).toContain('mori.');
    expect(item.files.map(file => file.path).sort())
      .toEqual(['manifest.json', 'main.js', 'README.md', ...manifest.assets].sort());
  }
  list[0].files[0].path = '改过的路径';
  list[1].files.length = 0;
  const next = officialExamples();
  expect(next[0].files[0].path).toBe('manifest.json');
  expect(next[1].files.length).toBeGreaterThan(1);
});

it('纸间微光只需主题能力，明暗各自有可见配色，底纹以本包小图片交付', () => {
  const paper = source('mori.paper');
  expect(paper.manifest.permissions).toEqual(['theme']);
  const apply = vi.fn<(theme: ThemeSpec) => void>();
  runInNewContext(paper.read('main.js'), { mori: { theme: { apply }, media: { asset: (name: string) => name } } }, { timeout: 500 });
  expect(apply).toHaveBeenCalledOnce();
  const theme = apply.mock.calls[0][0];
  expect(theme.light.background).not.toEqual(theme.dark.background);
  expect(theme.font).toBe('serif');
  expect(theme.light.button).not.toBe(theme.light.buttonText);
  for (const palette of [theme.dark, theme.light]) {
    const file = paper.files.find(f => f.path === palette.image);
    expect(file?.base64).toMatch(/^iVBORw0KGgo/);
    expect(atob(file?.base64 ?? '').length).toBeLessThanOrEqual(12 * 1024);
  }
});

it('札记无会话不写数据，重复事件、同名会话与系统行都不污染计数', () => {
  const journal = journalHarness();
  const lines: StoryMessage[] = [
    { id: 1, role: 'system', content: '隐藏提示' }, { id: 2, role: 'user', content: '甲' },
    { id: 3, role: 'assistant', content: '乙' }, { id: 3, role: 'assistant', content: '乙' },
  ];
  const empty = journal.run(null, lines, { type: 'action', id: 'mark' });
  expect(empty.panel.text).toContain('会话');
  expect(journal.storage.size + journal.variables.size).toBe(0);
  for (const type of ['session','message','message'] as const) {
    const { panel, handlers, shortcuts } = journal.run('a', lines, { type });
    expect(handlers.has('message')).toBe(true);
    expect(panel.text).toContain('2 条');
    expect(panel.text).not.toContain('隐藏提示');
    expect(shortcuts.size).toBe(1);
  }
  expect(journal.storage.size + journal.variables.size).toBe(0);
  const marked = journal.run('a', lines, { type: 'action', id: 'mark' });
  expect(marked.panel.text).toContain('乙');
  expect(journal.variables.size).toBeGreaterThan(0);
  expect(journal.run('b', [], { type: 'session' }).panel.text).not.toContain('乙');
  const restored = journal.run('a', [], { type: 'action', id: 'open' });
  expect(restored.dialogs[0].text).toContain('乙');
  journal.run('a', lines, { type: 'action', id: 'count' });
  expect(journal.storage.size).toBeGreaterThan(0);
  expect(journal.run('a', lines, { type: 'message' }).panel.text).toContain('1 条');
  expect(journal.run('b', lines, { type: 'session' }).panel.text).toContain('2 条');
  expect(journal.run('a', lines, { type: 'action', id: 'clear' }).panel.text).not.toContain('乙');
  expect(source('mori.journal').manifest.permissions.sort()).toEqual(['chat.read', 'events', 'storage', 'ui']);
});


it('手动摘录按 Unicode 字符截取，最近十二个会话独立保留，空白行不覆盖已有记录', () => {
  const journal = journalHarness();
  const mark = (session: string, content: string) => journal.run(session, [
    { id: 1, role: 'assistant', content },
  ], { type: 'action', id: 'mark' });
  const open = (session: string) => journal.run(session, [], { type: 'session' }).panel.text;
  for (let i = 1; i <= 12; i++) mark(String(i), '第' + i + '本');
  expect(open('1')).toContain('第1本');
  mark('13', '🌿'.repeat(120) + '不应保留的尾部');
  expect(open('1')).not.toContain('第1本');
  expect(open('2')).toContain('第2本');
  mark('13', '   ');
  expect(open('13')).toContain('🌿'.repeat(120));
  expect(open('13')).not.toContain('不应保留的尾部');
});

it('示例目录按清单生成，一次展开一个项目，重复打开互不共享文件对象', async () => {
  const catalog = exampleCatalog();
  const projects = [loadPaper(), loadJournal()];
  expect(catalog).toHaveLength(projects.length);
  for (const [i, entry] of catalog.entries()) {
    const selected = projects[i];
    const manifestText = selected.files.find(file => file.path === 'manifest.json')?.text;
    if (!manifestText || !('load' in entry)) throw new Error('缺少示例清单或读取入口');
    expect(metadata(manifestText)).toEqual({ id: entry.id, name: entry.name, summary: entry.summary });
    const loaded = await entry.load();
    expect(loaded).toEqual(selected);
    expect(loaded.files[0]).not.toBe(selected.files[0]);
    expect(loaded.files.filter(file => file.base64)).toHaveLength(entry.id === 'mori.paper' ? 2 : 0);
  }
});

it('示例图未按照静态图片材料交付时阻止生成空白项目', () => {
  const manifestText = JSON.stringify({ id: 'sample.test', name: '测试', description: '' });
  expect(() => example(manifestText, '', '', { 'assets/one.png': 'one.png' })).toThrow('未正确打包');
});
