import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { effectScope } from 'vue';
import { useAppStore } from '../store';
import { useConnectionProfiles } from './useConnectionProfiles';
import { useConnectionEdits, guardConnectionExit } from './useConnectionEdits';
import * as extra from '../api/auxApi';
import * as api from '../api';
import { askConfirm } from './useFeedback';

vi.mock('./useFeedback', async (original) => ({ ...await original<typeof import('./useFeedback')>(), askConfirm: vi.fn(), showToast: vi.fn() }));
vi.mock('../api/auxApi', () => ({
  getAuxApiConfig: vi.fn(), saveAuxApiConfig: vi.fn(), getConnectionFallbacks: vi.fn(), saveConnectionFallbacks: vi.fn(),
}));
vi.mock('../api', async original => ({
  ...await original<typeof import('../api')>(), getSettings: vi.fn(), listModels: vi.fn(async () => []), saveSettings: vi.fn(),
}));
vi.stubGlobal('localStorage', { getItem: () => null, setItem: vi.fn(), removeItem: vi.fn(), length: 0 });

beforeEach(() => {
  setActivePinia(createPinia());
  vi.clearAllMocks();
  vi.mocked(api.getSettings).mockResolvedValue({
    connections: [{ id: 'c1', name: '连接', base_url: '', model: 'old', enabled: true }], active_connection_id: 'c1',
  } as api.RuntimeSettings);
  vi.mocked(extra.getAuxApiConfig).mockResolvedValue({ connection_id: '', model_override: '' });
  vi.mocked(extra.getConnectionFallbacks).mockResolvedValue({});
  vi.mocked(extra.saveConnectionFallbacks).mockImplementation(async v => v);
  vi.mocked(extra.saveAuxApiConfig).mockImplementation(async v => v);
});

async function setup() {
  const profile = useConnectionProfiles();
  const group = useConnectionEdits(profile);
  await Promise.all([profile.load(), group.loadFallbacks(), group.loadAuxConfig()]);
  return { profile, ...group };
}

it('主连接失败时不提交备用地址，两个分组都保留', async () => {
  const state = await setup();
  state.profile.drafts.value[0].model = 'new';
  state.fallbackTextByConn.value.c1 = 'backup';
  vi.mocked(api.saveSettings).mockRejectedValueOnce(new Error('失败'));
  await state.onSaveConnectionsAndFallbacks();
  expect(extra.saveConnectionFallbacks).not.toHaveBeenCalled();
  expect(state.pendingGroups.value).toEqual(['主连接', '备用地址']);
});
it('备用地址失败后仅重试未保存的组，不覆盖晚到的编辑', async () => {
  const state = await setup();
  state.fallbackTextByConn.value.c1 = 'first';
  vi.mocked(extra.saveConnectionFallbacks).mockRejectedValueOnce(new Error('超时'));
  await state.onSaveConnectionsAndFallbacks();
  expect(state.profile.feedback.value?.kind).toBe('err');
  expect(state.pendingGroups.value).toEqual(['备用地址']);
  const pending = state.onSaveConnectionsAndFallbacks();
  state.fallbackTextByConn.value.c1 = 'later';
  await pending;
  expect(extra.saveConnectionFallbacks).toHaveBeenLastCalledWith({ c1: ['first'] });
  expect(state.fallbackTextByConn.value.c1).toBe('later');
  expect(state.pendingGroups.value).toEqual(['备用地址']);
  expect(api.saveSettings).not.toHaveBeenCalled();
});
it('副 API 独立保存并保留回执前继续输入的文字，改回已提交值即取消提醒', async () => {
  const state = await setup();
  state.auxConfig.value.model_override = 'first';
  expect(state.pendingGroups.value).toEqual(['副 API']);
  const pending = state.onSaveAuxConfig();
  state.auxConfig.value.model_override = 'later';
  await pending;
  expect(state.auxConfig.value.model_override).toBe('later');
  expect(state.pendingGroups.value).toEqual(['副 API']);
  state.auxConfig.value.model_override = 'first';
  expect(state.pendingGroups.value).toEqual([]);
});
it('关闭设置时只提醒未保存的分组，取消保留，明确放弃才退出', async () => {
  const state = await setup();
  const scope = effectScope();
  const store = useAppStore();
  store.settingsOpen = true;
  scope.run(() => guardConnectionExit(state.pendingGroups, state.busy));
  state.auxConfig.value.model_override = 'draft';
  vi.mocked(askConfirm).mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  store.settingsOpen = false;
  await Promise.resolve();
  expect(store.settingsOpen).toBe(true);
  expect(askConfirm).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining('副 API') }));
  store.settingsOpen = false;
  await Promise.resolve();
  expect(store.settingsOpen).toBe(false);
  scope.stop();
});
