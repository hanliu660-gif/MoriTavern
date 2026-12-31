import { createPinia, setActivePinia } from 'pinia';
import { effectScope, nextTick, ref } from 'vue';
import { expect, it, vi } from 'vitest';
import { getPromptInject } from '../api/settings';
import { useCharacterPresets } from '../stores/characterPresets';
import type { PromptInjectConfig } from '../api/types';
import { useActiveScriptPreset } from './useActiveScriptPreset';

vi.mock('../api/settings', () => ({ getPromptInject: vi.fn() }));

it('切换角色或解除绑定时立即移除旧面板，忽略晚到的旧预设', async () => {
  setActivePinia(createPinia());
  const bindings = useCharacterPresets();
  const cfg = (name: string) => ({
    active_preset_id: name, mode: 'st_preset', st_preset: { name, sampling: {}, prompt_order: [], prompts: [] },
  } as unknown as PromptInjectConfig);
  const global = ref(cfg('全局'));
  const cid = ref('一');
  let resolve!: (cfg: PromptInjectConfig) => void;
  vi.mocked(getPromptInject).mockImplementationOnce(() => new Promise(r => { resolve = r; }))
    .mockResolvedValueOnce(cfg('乙')).mockResolvedValueOnce(cfg('全局'));
  const scope = effectScope();
  const doc = scope.run(() => useActiveScriptPreset(cid, global))!;
  cid.value = '二';
  await nextTick();
  await nextTick();
  expect(doc.value?.name).toBe('乙');
  resolve(cfg('甲'));
  await nextTick();
  expect(doc.value?.name).toBe('乙');
  bindings.presetBindings = { 二: '全局' };
  await nextTick();
  await nextTick();
  expect(doc.value?.name).toBe('全局');
  scope.stop();
});
