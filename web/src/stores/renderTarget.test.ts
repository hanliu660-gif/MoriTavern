// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { nextTick } from 'vue';
import { useUiPrefsStore } from './uiPrefs';
import { registerCharacterIdProvider, registerSettingsSaver } from './storeBridge';

let id: string | null;
beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  setActivePinia(createPinia());
  id = 'a';
  registerCharacterIdProvider(() => id);
});
afterEach(() => { vi.useRealTimers(); });

it('切卡不丢失原卡的 HTML 开关，也不写入刚切到的卡', async () => {
  const ui = useUiPrefsStore();
  ui.setRenderHtml(true);
  await nextTick();
  id = 'b';
  ui.syncRenderHtmlToCurrent();
  await vi.advanceTimersByTimeAsync(350);
  expect(ui.renderHtml).toBe(false);
  expect(ui.renderHtmlOverrides).toEqual({ a: true });
  id = 'a';
  ui.syncRenderHtmlToCurrent();
  expect(ui.renderHtml).toBe(true);
});

it('未选卡的全局开关，在切换角色后仍只保存到全局', async () => {
  const ui = useUiPrefsStore();
  const save = vi.fn().mockResolvedValue(undefined);
  registerSettingsSaver(save);
  id = null;
  ui.setRenderHtml(true);
  id = 'b';
  await vi.advanceTimersByTimeAsync(350);
  expect(save).toHaveBeenCalledExactlyOnceWith({ render_html: true });
  expect(ui.renderHtmlOverrides).toEqual({});
  expect(ui.defaultRenderHtml).toBe(true);
});

it('前次全局保存失败不会回滚当前卡的独立偏好', async () => {
  const ui = useUiPrefsStore();
  let fail!: () => void;
  registerSettingsSaver(() => new Promise((_resolve, reject) => { fail = () => reject(new Error('disk')); }));
  id = null;
  ui.setRenderHtml(true);
  await vi.advanceTimersByTimeAsync(350);
  id = 'b';
  ui.syncRenderHtmlToCurrent();
  ui.setRenderHtml(false);
  ui.setRenderHtml(true);
  fail();
  await vi.advanceTimersByTimeAsync(350);
  expect(ui.renderHtmlOverrides).toEqual({ b: true });
  expect(ui.renderHtml).toBe(true);
  expect(ui.defaultRenderHtml).toBe(false);
});
