// @vitest-environment jsdom
import vm from 'node:vm';
import { shallowRef } from 'vue';
import { expect, it, vi } from 'vitest';
import { buildUnifiedCompatScript } from '../sandbox/th-runtime';
import type { StPresetDocument } from '../api/types';
import { useTavernRuntimeHub } from './useTavernRuntimeHub';
import { savePanelSwitches } from './presetSwitches';

const order = [{ identifier: 'b', enabled: true }, { identifier: 'a', enabled: false }];
function fixture(ok: boolean) {
  const doc = {
    libraryId: 'library-1', name: '同名', sampling: {}, prompt_order: order,
    prompts: ['a', 'extra', 'b'].map(identifier => ({ identifier, name: identifier, enabled: true, content: '保留' })),
  } as unknown as StPresetDocument;
  const hub = useTavernRuntimeHub({ activePreset: shallowRef(doc), currentCharacterId: shallowRef('card-1') });
  const snapshot = hub.buildSnapshot({ iframeName: 'TH-script-panel--panel' });
  hub.dispose();
  const call = vi.fn().mockResolvedValue({ ok });
  const listeners: Record<string, (e: { isTrusted: boolean }) => void> = {};
  const ctx = vm.createContext({
    parent: { postMessage: vi.fn() }, __kdResourceTavernCall: call, setTimeout, clearTimeout,
    addEventListener: (name: string, fn: typeof listeners[string]) => { listeners[name] = fn; },
  });
  vm.runInContext(buildUnifiedCompatScript({ mode: 'resource-frame', channel: 'test', snapshot, installDomViewport: false }), ctx);
  const st = vm.runInContext('SillyTavern.getContext()', ctx);
  const read = () => st.chatCompletionSettings.prompt_order[0].order;
  const toggle = (trusted: boolean) => {
    listeners.click?.({ isTrusted: trusted });
    const rows = read();
    rows[0].enabled = false;
    rows[1].enabled = true;
    return st.saveSettingsDebounced();
  };
  return { call, read, st, toggle };
}

it('脚本读取生成顺序，未排序定义只保留在定义中', () => {
  const { read, st } = fixture(true);
  expect(st.chatCompletionSettings.prompts).toHaveLength(3);
  expect(read()).toEqual(order);
});

it('面板一次点选只上报同组变化，等宿主确认后再更新快照', async () => {
  const { call, toggle, read } = fixture(true);
  const pending = toggle(true);
  expect(read()).toEqual(order);
  await pending;
  const changes = [{ identifier: 'b', enabled: false }, { identifier: 'a', enabled: true }];
  expect(call).toHaveBeenCalledExactlyOnceWith('preset-switches', [{ presetId: 'library-1', characterId: 'card-1', changes }]);
  expect(read()).toEqual(changes);
});

it('无实际点击不发请求，拒绝时重读仍为原值', async () => {
  const { call, toggle, read, st } = fixture(false);
  await toggle(false);
  await st.saveSettingsDebounced();
  expect(call).not.toHaveBeenCalled();
  await toggle(true);
  expect(call).toHaveBeenCalledTimes(1);
  expect(read()).toEqual(order);
});

const api = vi.hoisted(() => ({ get: vi.fn(), update: vi.fn(), confirm: vi.fn(), toast: vi.fn() }));
vi.mock('../api/presets', () => ({ getPreset: api.get, updatePreset: api.update }));
vi.mock('./useFeedback', () => ({ askConfirm: api.confirm, showToast: api.toast }));

function panel() {
  vi.clearAllMocks();
  const doc = {
    libraryId: 'bound', name: '共用', prompt_order: order,
    prompts: [{ identifier: 'a', name: '一' }, { identifier: 'b', name: '二' }],
  } as unknown as StPresetDocument & { libraryId: string };
  const request = { characterId: 'card', presetId: 'bound', changes: [{ identifier: 'a', enabled: true }] };
  const refresh = vi.fn();
  api.get.mockResolvedValue({ id: 'bound', name: doc.name, document: doc, updated_at: 10 });
  api.confirm.mockResolvedValue(true);
  return { doc, request, refresh };
}

it('确认列出所有受影响角色的范围，发往角色生效的库项且没有正文', async () => {
  const { doc, request, refresh } = panel();
  api.update.mockResolvedValueOnce({ ok: true, preset: { id: 'bound', document: { prompt_order: request.changes } } });
  expect(await savePanelSwitches(request, () => doc, 'card', refresh)).toBe(true);
  expect(api.confirm).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining('所有角色') }));
  expect(api.update).toHaveBeenCalledExactlyOnceWith('bound', {
    switches: { character_id: 'card', updated_at: 10, changes: request.changes },
  });
  expect(refresh).toHaveBeenCalledOnce();
});

it('取消、过期、切卡及伪造的条目标识均不会改写预设', async () => {
  const { doc, request } = panel();
  const save = (raw: unknown) => savePanelSwitches(raw, () => doc, 'card');
  expect(await save({ ...request, characterId: 'other' })).toBe(false);
  expect(await save({ ...request, presetId: 'other' })).toBe(false);
  expect(await save({ ...request, changes: [{ identifier: 'unused', enabled: true }] })).toBe(false);
  expect(await save({ ...request, changes: [...request.changes, ...request.changes] })).toBe(false);
  expect(api.get).not.toHaveBeenCalled();
  api.confirm.mockResolvedValueOnce(false);
  expect(await save(request)).toBe(false);
  let current: typeof doc | null = doc;
  api.confirm.mockImplementationOnce(() => { current = null; return true; });
  expect(await savePanelSwitches(request, () => current, 'card')).toBe(false);
  api.get.mockResolvedValueOnce({ id: 'bound', updated_at: 11, document: { ...doc, prompt_order: [] } });
  expect(await save(request)).toBe(false);
  expect(api.update).not.toHaveBeenCalled();
});

it('拒绝、异常及未反映开关的成功回包都要求重读', async () => {
  const { doc, request, refresh } = panel();
  api.update.mockResolvedValueOnce({ ok: false }).mockRejectedValueOnce(new Error('中断'))
    .mockResolvedValueOnce({ ok: true, preset: { id: 'bound', document: doc } });
  for (let i = 0; i < 3; i++) expect(await savePanelSwitches(request, () => doc, 'card', refresh)).toBe(false);
  expect(refresh).toHaveBeenCalledTimes(3);
  expect(api.toast).toHaveBeenCalledTimes(3);
});
