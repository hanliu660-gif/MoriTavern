// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { restoreNativeDialogs, type DialogTarget } from './nativeDialogs';
import {
  askConfirm,
  registerFeedbackHost,
  resetFeedbackState,
  submitActiveDialog,
  useFeedbackState,
} from './composables/useFeedback';

/**
 * 端到端回归：桌面端启动时 restoreNativeDialogs() 移除 Tauri 异步 confirm 覆写并装入同步兜底后，
 * 当 FeedbackHost 已挂载时，askConfirm 100% 走应用内非阻塞模态并正常结算，不被同步兜底 false 短路。
 */
describe('restoreNativeDialogs + askConfirm 端到端（回归）', () => {
  it('桌面端装完兜底且 FeedbackHost 在场时，askConfirm 走应用内非阻塞模态并正常结算', async () => {
    resetFeedbackState();
    const unregister = registerFeedbackHost();
    try {
      const fakeWindow: DialogTarget = {
        confirm: async () => true,
        alert: async () => undefined,
      };
      vi.stubGlobal('window', fakeWindow);

      restoreNativeDialogs(fakeWindow);
      expect(typeof fakeWindow.confirm).toBe('function');

      const { activeDialog } = useFeedbackState();
      const p = askConfirm({ title: '删除确认', message: '确定删除？' });
      expect(activeDialog.value?.message).toBe('确定删除？');
      submitActiveDialog();
      expect(await p).toBe(true);
    } finally {
      unregister();
      resetFeedbackState();
    }
  });
});
