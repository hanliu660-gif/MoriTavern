// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import { variableChange } from './variables';
import { captureStory } from './context';
import { request } from '../api/client';

vi.mock('../api/client', async orig => ({ ...await orig<typeof import('../api/client')>(), request: vi.fn() }));
const io = vi.mocked(request);
beforeEach(() => {
  vi.clearAllMocks();
  setActivePinia(createPinia());
  const state = useAppStore();
  state.currentCharacterId = 'C';
  state.currentSessionId = 'S';
  state.messages = [
    { id: 10, role: 'assistant', content: '好。', extra: { mvu: { stat_data: { mood: [8, '愉快'] } } } },
    { id: 11, role: 'user', content: '继续。', extra: {} },
  ];
  io.mockResolvedValue({ data: { mood: [8, '愉快'] } });
});

it('确认时显示去包装的值，末条角色消息后有用户消息也不会写错，取消原样保留', async () => {
  const state = useAppStore();
  const approve = vi.fn(async (_text: string) => false);
  const saved = await variableChange(state, captureStory(state), 'mood', 10, approve);
  expect(saved).toBe(false);
  expect(approve.mock.calls[0][0]).toContain('原值\n8\n新值\n10');
  expect(io).toHaveBeenCalledTimes(1);
  expect(state.messages[0].extra.mvu).toEqual({ stat_data: { mood: [8, '愉快'] } });
  expect(state.messages[1].extra).toEqual({});
});
it('角色消息与独立变量树不同步时不能覆盖原值', async () => {
  const state = useAppStore();
  io.mockResolvedValueOnce({ data: { mood: 4 } });
  const approve = vi.fn(async () => true);
  await expect(variableChange(state, captureStory(state), 'mood', 10, approve)).rejects.toThrow(/不同步/);
  expect(approve).not.toHaveBeenCalled();
  expect(io).toHaveBeenCalledTimes(1);
});
it('快照为空、键非法或已超限时不发更改', async () => {
  const state = useAppStore();
  const valid = async () => true;
  const t = captureStory(state);
  for (const key of ['constructor', 'prototype', 'bad/key']) await expect(variableChange(state, t, key, 1, valid)).rejects.toThrow();
  await expect(variableChange(state, t, 'mood', 'x'.repeat(65536), valid)).rejects.toThrow();
  state.messages = [];
  await expect(variableChange(state, t, 'mood', 1, valid)).rejects.toThrow();
  expect(io).not.toHaveBeenCalled();
});
