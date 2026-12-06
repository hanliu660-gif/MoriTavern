// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';
import { buildReplyPreview, dispatchBackgroundReplyNotification } from './useReplyNotify';

describe('useReplyNotify', () => {
  it('strips think/HTML tags and trims preview text cleanly', () => {
    const raw = '<think>内部思考</think><p>你好呀，<strong>欢迎来到森屿酒馆</strong>！</p>';
    expect(buildReplyPreview(raw, 20)).toBe('你好呀， 欢迎来到森屿酒馆 ！');
    expect(buildReplyPreview('   ')).toBe('点击返回查看最新回复');
  });

  it('updates document title and fires Notification when granted', async () => {
    setActivePinia(createPinia());
    const ctor = vi.fn();
    class MockNotification {
      static permission = 'granted';
      onclick: (() => void) | null = null;
      close = vi.fn();
      constructor(title: string, opts?: NotificationOptions) {
        ctor(title, opts);
      }
    }
    vi.stubGlobal('Notification', MockNotification);
    await dispatchBackgroundReplyNotification('苏天晴 已回复', '茶已经泡好啦');
    expect(document.title).toContain('【新回复】');
    expect(ctor).toHaveBeenCalledWith('苏天晴 已回复', expect.objectContaining({ body: '茶已经泡好啦' }));
    vi.unstubAllGlobals();
  });
});
