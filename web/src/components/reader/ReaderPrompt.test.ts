// @vitest-environment happy-dom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { h } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import * as api from '../../api/presets';
import * as settings from '../../api/settings';
import type { PromptInjectConfig, PresetLibraryEntry } from '../../api/types';
import { useCharacterPresets } from '../../stores/characterPresets';
import ReaderPrompt from './ReaderPrompt.vue';
import Bindings from './Bindings.vue';
import { useChatTopbarController } from '../chat/useChatTopbarController';
import { useAppStore } from '../../store';

const platform = vi.hoisted(() => ({ android: false }));
vi.mock('../../platform', async importOriginal => ({
  ...await importOriginal<typeof import('../../platform')>(),
  get isAndroid() { return platform.android; },
}));

const imported = { id: 'a', name: '秋日来信', updated_at: 1, prompt_count: 1, has_sampling: false, is_active: true };
const entry: PresetLibraryEntry = {
  ...imported, document: { name: imported.name, prompts: [], sampling: {}, prompt_order: [] },
};
const original = () => ({
  mode: 'simple', simple: { word_count_enabled: true, word_count: 500 },
  floors: [{ id: 'old' }], st_preset: null, active_preset_id: null,
} as PromptInjectConfig);
const active = () => ({ ...original(), mode: 'st_preset' as const, active_preset_id: 'a', st_preset: entry.document });
enableAutoUnmount(afterEach);
afterEach(() => vi.restoreAllMocks());

async function setup(cfg = original(), bound = false) {
  setActivePinia(createPinia());
  const library = useCharacterPresets();
  const store = useAppStore();
  store.currentCharacterId = 'c';
  store.promptInject = cfg;
  vi.spyOn(store, 'activateDefaultPreset').mockImplementation(async () => {
    store.applyPromptInjectConfig({ ...original(), mode: 'st_preset' });
    return [{ ...imported, is_active: false }];
  });
  vi.spyOn(store, 'loadPresetRegexScripts').mockResolvedValue(undefined);
  vi.spyOn(settings, 'getPromptInject').mockResolvedValue(cfg);
  vi.spyOn(api, 'listPresets').mockResolvedValue({
    ok: true, active_id: 'a', presets: [imported], character_bindings: bound ? { c: 'a', other: 'a' } : {},
  });
  const activate = vi.spyOn(api, 'activatePreset').mockResolvedValue({ ok: true, preset: entry, presets: [imported], config: active() });
  const bind = vi.spyOn(api, 'bindCharacterPreset').mockResolvedValue({
    ok: true, character_id: 'c', preset_id: null, character_bindings: { other: 'a' },
  });
  const view = mount({
    setup() {
      const chat = useChatTopbarController();
      return () => h(ReaderPrompt, { chat });
    },
  });
  const wrap = view.getComponent(ReaderPrompt);
  const chat = wrap.props('chat');
  await flushPromises();
  return { wrap, store, chat, activate, bind, library };
}

it('打开直接显示一份自带预设和已导入项，原有设置在选择前保持不变', async () => {
  const { wrap, store, activate } = await setup();
  expect(wrap.findAll('.presetChoice').map(b => b.find('b').text())).toEqual(['默认预设', imported.name]);
  expect(wrap.text()).toContain('导入预设');
  expect(wrap.text()).not.toContain('原有设置');
  expect(wrap.text()).not.toMatch(/注入|简单模式|楼层|六层|跟随全局|管理预设/);
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe('默认预设');
  expect(store.activateDefaultPreset).not.toHaveBeenCalled();
  expect(activate).not.toHaveBeenCalled();
});

it('未定制的初始配置使用自带预设，选择导入项后同步顶栏和正则', async () => {
  const cfg = original();
  cfg.simple.word_count_enabled = false;
  const { wrap, chat, store, activate } = await setup(cfg);
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe('默认预设');
  await wrap.findAll('.presetChoice')[1].trigger('click');
  await flushPromises();
  expect(activate).toHaveBeenCalledWith('a');
  expect(store.promptInject).toEqual(active());
  expect(store.loadPresetRegexScripts).toHaveBeenCalledWith('c');
  expect(mount(Bindings, { props: { chat } }).text()).toContain(imported.name);
});

it('导入只入库，不覆盖生效项或全局正则', async () => {
  const { wrap, activate } = await setup();
  const upload = vi.spyOn(api, 'importPresetFile').mockResolvedValue({
    ok: true, active_id: null, preset: entry, presets: [imported], imported_regex: 0,
  });
  const file = new File(['{}'], '示例.json');
  const input = wrap.get('input[type=file]');
  Object.defineProperty(input.element, 'files', { value: [file] });
  await input.trigger('change');
  await flushPromises();
  expect(upload).toHaveBeenCalledWith(file, { activate: false });
  expect(activate).not.toHaveBeenCalled();
  expect(wrap.text()).toContain('已导入');
});

it('角色绑定优先，切回自带时保留旧内容和其他角色的绑定，忽略库中残留的激活标记', async () => {
  const { wrap, store, bind, library } = await setup(original(), true);
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe(imported.name);
  expect(wrap.text()).toContain('绑定');
  await wrap.findAll('.presetChoice')[0].trigger('click');
  await flushPromises();
  expect(store.activateDefaultPreset).not.toHaveBeenCalled();
  expect(store.promptInject).toEqual(original());
  expect(bind).toHaveBeenCalledWith('c', null);
  expect(library.presetBindings).toEqual({ other: 'a' });
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe('默认预设');
});

it('保存失败不解除角色绑定，不误报成功', async () => {
  const { wrap, store, bind } = await setup(active(), true);
  vi.mocked(store.activateDefaultPreset).mockRejectedValueOnce(new Error('失败'));
  await wrap.findAll('.presetChoice')[0].trigger('click');
  await flushPromises();
  expect(bind).not.toHaveBeenCalled();
  expect(wrap.get('[role=alert]').text()).toContain('失败');
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe(imported.name);
});

it('角色解绑失败仍显示实际生效项，再点选重试时不重复激活', async () => {
  const { wrap, store, bind } = await setup(active(), true);
  bind.mockRejectedValueOnce(new Error('失败'));
  const builtin = wrap.findAll('.presetChoice')[0];
  await builtin.trigger('click');
  await flushPromises();
  expect(wrap.get('[role=alert]').text()).toContain('解除角色绑定失败');
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe(imported.name);
  await builtin.trigger('click');
  await flushPromises();
  expect(store.activateDefaultPreset).toHaveBeenCalledTimes(1);
  expect(bind).toHaveBeenCalledTimes(2);
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe('默认预设');
});

it('误选其他 JSON 时保留使用中的预设，允许重新选择文件', async () => {
  const { wrap, activate, store } = await setup(active());
  const upload = vi.spyOn(api, 'importPresetFile').mockRejectedValue(new Error('无效文件'));
  const file = new File(['{}'], '其他.json');
  const input = wrap.get('input[type=file]');
  Object.defineProperty(input.element, 'files', { value: [file] });
  await input.trigger('change');
  await flushPromises();
  expect(wrap.get('[role=alert]').text()).toContain('导入失败');
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe(imported.name);
  expect(activate).not.toHaveBeenCalled();
  expect(store.activateDefaultPreset).not.toHaveBeenCalled();
  await input.trigger('change');
  await flushPromises();
  expect(upload).toHaveBeenCalledTimes(2);
});


it.each([true, false])('Android=%s 下预设文件选择不误限 MIME，错误文件可返回重选', async android => {
  platform.android = android;
  try {
    const { wrap } = await setup();
    const input = wrap.get('input[type=file]');
    expect(input.attributes('accept')).toBe(android ? undefined : '.json,application/json');
    const upload = vi.spyOn(api, 'importPresetFile').mockRejectedValue(new Error('无法解析'));
    Object.defineProperty(input.element, 'files', { value: [new File(['?'], '错误文件')] });
    await input.trigger('change');
    await flushPromises();
    expect(upload).toHaveBeenCalledOnce();
    expect(wrap.get('[role="alert"]').text()).toContain('JSON');
    expect(wrap.get('.presetImport').attributes('disabled')).toBeUndefined();
  } finally { platform.android = false; }
});

it('从正在使用的酒馆预设切回自带，仅更新选中状态，不改写正文、旧设置或正则', async () => {
  const cfg = active();
  const before = JSON.stringify(cfg);
  const { wrap, store } = await setup(cfg);
  await wrap.findAll('.presetChoice')[0].trigger('click');
  await flushPromises();
  expect(store.activateDefaultPreset).toHaveBeenCalledWith();
  expect(settings.getPromptInject).toHaveBeenCalledTimes(1);
  expect(JSON.stringify(cfg)).toBe(before);
  expect(wrap.get('[aria-pressed="true"] b').text()).toBe('默认预设');
});
