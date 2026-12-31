// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { useTavernRuntimeHub, type RegisteredHubFrame } from './useTavernRuntimeHub';
import { useTavernSlashBridge } from './useTavernSlashBridge';

afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

it('角色卡命令绑定到一次挂载，重新使用同一注册信息也不接管前一次命令', async () => {
  const calls: Array<() => boolean> = [];
  const win = { postMessage: vi.fn() };
  const frame = document.createElement('iframe');
  document.body.append(frame);
  const sender: RegisteredHubFrame = { channel: 'panel', nonce: 'same', kind: 'sandbox', win, frame };
  const hub = useTavernRuntimeHub({
    executeSlash: async (_cmd, valid) => {
      calls.push(valid);
      return { ok: true, pipe: '仅供原页面', outputs: [] };
    },
  });
  const send = () => hub.handleFrameMessage({ type: 'tavern-slash', id: 'one', command: '/pass ok' }, sender);
  try {
    const release = hub.registerFrame(sender);
    expect(send()).toBe(true);
    expect(calls[0]()).toBe(true);
    hub.registerFrame(sender);
    expect(calls[0]()).toBe(false);
    release();
    expect(send()).toBe(true);
    expect(calls[1]()).toBe(true);
    frame.remove();
    expect(calls[1]()).toBe(false);
    expect(send()).toBe(false);
    await Promise.resolve();
    expect(calls).toHaveLength(2);
    expect(win.postMessage).not.toHaveBeenCalled();
  } finally { hub.dispose(); }
});

it.each(['host', 'frame'])('等待期间失效时，宿主和页面的约束都不能被覆盖 · %s', async (target) => {
  vi.useFakeTimers();
  const alive = { host: true, frame: true };
  const onCardSend = vi.fn();
  const bridge = useTavernSlashBridge({ isCurrent: () => alive.host, onCardSend });
  const pending = bridge.executeTavernSlash('/delay 10 | /send 只属于这一页', { isCurrent: () => alive.frame });
  alive[target as keyof typeof alive] = false;
  await vi.advanceTimersByTimeAsync(12);
  expect((await pending).ok).toBe(false);
  expect(onCardSend).not.toHaveBeenCalled();
});

it('最后一段是等待时，离开的卡片也不会得到成功回执', async () => {
  vi.useFakeTimers();
  let valid = true;
  const bridge = useTavernSlashBridge({ isCurrent: () => valid });
  const pending = bridge.executeTavernSlash('/delay 2');
  valid = false;
  await vi.advanceTimersByTimeAsync(4);
  expect((await pending).ok).toBe(false);
});
