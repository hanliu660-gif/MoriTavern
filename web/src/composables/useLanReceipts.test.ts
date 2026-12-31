// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { mount } from '@vue/test-utils';
import { getLanReceiveState } from '../api/sync';
import { announceLanState, useLanReceipts } from './useLanReceipts';
import { showToast } from './useFeedback';

vi.mock('../api/sync', () => ({ getLanReceiveState: vi.fn() }));
vi.mock('./useFeedback', () => ({ showToast: vi.fn() }));

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(getLanReceiveState).mockResolvedValue({ active: true, receiving: false, receive_revision: 1 });
});
afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
});

function mountReceipts() {
  const store = {
    importedScriptCheckPending: true,
    resetImportedScriptAuthorizations: vi.fn().mockResolvedValue(undefined),
  };
  const host = mount(defineComponent({
    setup() {
      useLanReceipts(store);
      return () => h('div');
    },
  }));
  return { host, store };
}

it('主机收到角色后详情核对失败，接收序号不变仍在下一次成功轮询补核一次', async () => {
  const { host, store } = mountReceipts();
  try {
    announceLanState({ active: true, receiving: false, receive_revision: 1 });
    await vi.advanceTimersByTimeAsync(50);
    expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledOnce();
    store.importedScriptCheckPending = false;
    await vi.advanceTimersByTimeAsync(8_000);
    expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledTimes(2);
    expect(showToast).not.toHaveBeenCalled();
  } finally { host.unmount(); }
});

it('收件结束后只补核两次，持续失败提示用户，返回前台可以恢复', async () => {
  const { host, store } = mountReceipts();
  try {
    announceLanState({ active: false, receiving: false, receive_revision: 1 });
    await vi.advanceTimersByTimeAsync(45_000);
    expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledTimes(3);
    expect(getLanReceiveState).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledOnce();
    store.importedScriptCheckPending = false;
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(5_000);
    expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledTimes(4);
  } finally { host.unmount(); }
});

it('只发布本机收件状态，界面恢复时不广播完整主机信息', () => {
  const delivered = vi.fn();
  const local = { active: true, receiving: false, receive_revision: 1 };
  const rich = { ...local, privateDetails: 'example' };
  window.addEventListener('mori:sync-lan-status', delivered, { once: true });
  announceLanState(rich);
  expect(delivered.mock.calls[0][0].detail).toEqual(local);
});
