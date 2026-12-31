import { createPinia, setActivePinia } from 'pinia';
import { expect, it, vi } from 'vitest';
import { useModelConnStore } from './modelConn';
const request = vi.hoisted(() => vi.fn());
vi.mock('../api', () => ({ testConnect: request }));

it('重测只接受最近的已保存连接回执，切换连接后旧成功不再写回', async () => {
  setActivePinia(createPinia());
  const store = useModelConnStore();
  let delayed!: (result: unknown) => void;
  const stale = () => request.mockImplementationOnce(() => new Promise(resolve => { delayed = resolve; }));
  stale();
  const first = store.testConnection();
  request.mockResolvedValueOnce({ ok: true, message: '在线', models: ['新模型'] });
  await store.testConnection();
  delayed({ ok: false, message: '过期' });
  await first;
  expect(store.connStatus).toBe('ok');
  expect(store.connMessage).toBe('在线');
  stale();
  const pending = store.testConnection();
  store.setModels([]);
  delayed({ ok: true, message: '原连接', models: ['旧模型'] });
  await pending;
  expect(store.connStatus).toBe('unknown');
  expect(store.models).toEqual([]);
  expect(request).toHaveBeenLastCalledWith();
});

