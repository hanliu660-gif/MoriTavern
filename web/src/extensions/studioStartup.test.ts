// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { createPluginBridge } from './bootstrap';
import { pluginApi } from './api';
import { useAppStore } from '../store';

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function session(load: () => Promise<unknown>) {
  setActivePinia(createPinia());
  const project = { libraryId: 'library', items: [], retained: [], safeMode: false };
  vi.spyOn(pluginApi, 'library').mockResolvedValue(project);
  const bridge = createPluginBridge(useAppStore(), load);
  const host = await bridge.ensure();
  return { bridge, host };
}

function paused() {
  let resolve!: () => void;
  const result = new Promise<void>(done => { resolve = done; });
  return { load: vi.fn(() => result), resolve };
}

it('工作台未加载时留在扩展管理，失败后可重开并正常退出', async () => {
  const load = vi.fn().mockRejectedValueOnce(new Error('missing chunk')).mockResolvedValue(undefined);
  const { bridge } = await session(load);
  try {
    await expect(bridge.openEditor()).rejects.toThrow('工作台');
    expect(bridge.editor.value).toBeUndefined();
    expect(await bridge.leaveEditor()).toBe(true);
    await bridge.openEditor();
    expect(load).toHaveBeenCalledTimes(2);
    expect(bridge.editor.value?.host.libraryId).toBe('library');
    bridge.mountEditor({ requestClose: async () => true });
    expect(await bridge.leaveEditor()).toBe(true);
  } finally { bridge.release(); }
});

it.each(['离开扩展管理', '切库', '退出'] as const)('工作台预载时%s，迟到结果不能打开编辑器', async reason => {
  const gate = paused();
  const { bridge, host } = await session(gate.load);
  try {
    let active = true;
    const open = bridge.openEditor(undefined, () => active);
    await vi.waitFor(() => expect(gate.load).toHaveBeenCalledOnce());
    expect(bridge.editor.value).toBeUndefined();
    if (reason === '切库') await host.refresh(undefined, undefined, { libraryId: 'second', items: [], retained: [], safeMode: false });
    if (reason === '离开扩展管理') active = false;
    if (reason === '退出') bridge.release();
    gate.resolve();
    await open;
    expect(bridge.editor.value).toBeUndefined();
  } finally { gate.resolve(); bridge.release(); }
});

it('重复点击只进行一次工作台预载', async () => {
  const gate = paused();
  const { bridge } = await session(gate.load);
  try {
    const first = bridge.openEditor();
    const second = bridge.openEditor();
    await vi.waitFor(() => expect(gate.load).toHaveBeenCalledOnce());
    expect(bridge.editor.value).toBeUndefined();
    gate.resolve();
    await Promise.all([first, second]);
    expect(gate.load).toHaveBeenCalledOnce();
    expect(bridge.editor.value?.host.libraryId).toBe('library');
  } finally { gate.resolve(); bridge.release(); }
});

it('加载不返回时超时退出，等来的旧结果不覆盖新操作', async () => {
  const gate = paused();
  const { bridge } = await session(gate.load);
  try {
    vi.useFakeTimers();
    const opening = expect(bridge.openEditor()).rejects.toThrow('工作台');
    await vi.advanceTimersByTimeAsync(10_001);
    await opening;
    expect(bridge.editor.value).toBeUndefined();
    gate.resolve();
    await vi.advanceTimersByTimeAsync(1);
    expect(bridge.editor.value).toBeUndefined();
  } finally { gate.resolve(); bridge.release(); }
});
