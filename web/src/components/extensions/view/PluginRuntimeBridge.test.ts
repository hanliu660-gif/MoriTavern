// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { pluginApi } from '../../../extensions/api';
import type { PluginInfo, PluginLibrary, PluginStorage } from '../../../extensions/contract';
import type { StoryState } from '../../../extensions/context';
import { officialExamples } from '../../../extensions/examples';
import { createRuntime } from '../../../extensions/runtime';
import { readManifest } from '../../../extensions/studio/files';
import { listQuickBarRuntimeActions } from '../../../utils/quickBar';
import { runExample } from './exampleBridge.test-helpers';
import PluginAccess from './PluginAccess.vue';
import PluginSurface from './PluginSurface.vue';

vi.mock('../../../composables/useFeedback', () => ({ showToast: vi.fn() }));
afterEach(() => { vi.restoreAllMocks(); });

it('正式运行入口使用内置札记和纸面，切换同名会话、故障、安全模式均撤离过期画面', async () => {
  const examples = officialExamples();
  const storage = new Map<string, PluginStorage>();
  const items: PluginInfo[] = examples.map(example => ({
    manifest: readManifest(example.files), revision: 'installed', digest: 'local', settings: {},
    previous: null, lastError: null, failures: 0, enabled: true,
  }));
  const library: PluginLibrary = { libraryId: 'local', safeMode: false, retained: [], items };
  const state: StoryState = {
    currentCharacterId: 'hero', currentSessionId: 'here', chatRevision: 1, chatUnavailable: false, generating: false,
    sessions: ['here', 'there'].map(id => ({ id, character_id: 'hero', title: '同名会话' })),
    messages: [{ id: 10, role: 'assistant', content: '窗外传来清脆的铃响。', extra: {} }],
  };
  vi.spyOn(pluginApi, 'library').mockResolvedValue(library);
  vi.spyOn(pluginApi, 'source').mockImplementation(async target => {
    const demo = examples.find(ex => ex.id === target.id);
    if (!demo) throw new Error('找不到示例');
    return { files: demo.files, manifest: readManifest(demo.files), digest: 'local' };
  });
  const run = vi.spyOn(pluginApi, 'run').mockImplementation(async (target, event, context) => {
    const manifest = items.find(info => info.manifest.id === target.id)?.manifest;
    if (!manifest) throw new Error('示例清单缺失');
    const reply = runExample({
      manifest, hostVersion: manifest.minHostVersion, preview: false, settings: {},
      event, context, storage: storage.get(target.id) ?? {},
    });
    storage.set(target.id, reply.storage);
    return { ...reply, revision: target.revision, elapsedMs: 2 };
  });
  const effect = vi.fn(async () => undefined);
  const fault = vi.fn();
  const runtime = createRuntime({
    state, appearance: () => ({ dark: false, mobile: false, theme: 'dusk' }), effect, fault, trace: vi.fn(),
  });
  const surface = mount(PluginSurface, { attachTo: document.body });
  const access = mount(PluginAccess, { props: { id: 'mori.journal' }, attachTo: document.body });
  try {
    await runtime.sync(library);
    expect(fault).not.toHaveBeenCalled();
    expect(document.querySelector('style[data-mori-skin]')).not.toBeNull();
    const quick = listQuickBarRuntimeActions().find(button => button.label === '旅途札记');
    expect(quick).toBeDefined();
    quick?.onClick();
    await flushPromises();
    expect(surface.text()).toContain('1 条');
    await surface.get('[data-mori-action="mark"]').trigger('click');
    await flushPromises();
    await access.get('[data-mori-panels]').trigger('click');
    expect(surface.text()).toContain('窗外传来清脆的铃响。');
    state.currentSessionId = 'there';
    state.messages = [];
    state.chatRevision++;
    await runtime.emit({ type: 'session' });
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    await access.get('[data-mori-panels]').trigger('click');
    expect(surface.text()).not.toContain('铃响');
    expect(surface.text()).toContain('0 条');
    run.mockRejectedValueOnce(new Error('模拟执行中止'));
    await runtime.emit({ type: 'message' });
    expect(fault).toHaveBeenCalledOnce();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    expect(access.find('button').exists()).toBe(false);
    expect(listQuickBarRuntimeActions()).toHaveLength(0);
    expect(document.querySelector('style[data-mori-skin]')).not.toBeNull();
    await runtime.sync({ ...library, safeMode: true });
    expect(document.querySelector('style[data-mori-skin]')).toBeNull();
    const calls = run.mock.calls.length;
    quick?.onClick();
    await flushPromises();
    expect(run.mock.calls).toHaveLength(calls);
    expect(effect).not.toHaveBeenCalled();
  } finally { runtime.clear(); surface.unmount(); access.unmount(); }
});
