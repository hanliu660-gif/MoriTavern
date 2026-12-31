// @vitest-environment jsdom
import { defineComponent, effectScope, nextTick, ref } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import { useLocalPanel } from './useLocalPanel';

const pane = (name: string) => defineComponent({ name, render: () => null });
const panel = pane('DemoPane');
const next = pane('NextPane');
type Bundle = { default: typeof panel };

function subject() {
  const scope = effectScope();
  const show = ref(false);
  const load = vi.fn<() => Promise<Bundle>>().mockResolvedValue({ default: panel });
  const state = scope.run(() => useLocalPanel(() => show.value, load));
  if (!state) throw new Error('测试作用域无效');
  return { ...state, show, load, scope };
}
afterEach(() => { vi.useRealTimers(); });

it('本机面板可见才读取，二次显示复用已完成的组件定义', async () => {
  const s = subject();
  expect(s.load).not.toHaveBeenCalled();
  s.show.value = true;
  await vi.waitFor(() => expect(s.component.value).toBe(panel));
  s.show.value = false;
  await nextTick();
  s.show.value = true;
  await nextTick();
  expect(s.load).toHaveBeenCalledOnce();
  s.scope.stop();
});

it('失败后只在用户主动重试时加载，离开后拒收迟到的回执', async () => {
  const s = subject();
  s.load.mockRejectedValueOnce(new Error('断开'));
  s.show.value = true;
  await vi.waitFor(() => expect(s.failed.value).toBe(true));
  expect(s.load).toHaveBeenCalledOnce();
  let finish: (value: Bundle) => void = () => { throw new Error('未开始读取'); };
  s.load.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  s.retry();
  expect(s.failed.value).toBe(false);
  s.scope.stop();
  finish({ default: panel });
  await nextTick();
  expect(s.component.value).toBeUndefined();
});

it('等待超时后可再试，前一次的迟到内容不会替换本次面板', async () => {
  vi.useFakeTimers();
  const s = subject();
  let finish: (value: Bundle) => void = () => { throw new Error('未开始读取'); };
  s.load.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  s.show.value = true;
  await nextTick();
  await vi.advanceTimersByTimeAsync(12_000);
  expect(s.failed.value).toBe(true);
  s.retry();
  await nextTick();
  finish({ default: next });
  await nextTick();
  expect(s.load).toHaveBeenCalledTimes(2);
  expect(s.component.value).toBe(panel);
  s.scope.stop();
  expect(vi.getTimerCount()).toBe(0);
});
