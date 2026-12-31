// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import * as syncApi from '../api/sync';
import { useAutoSync } from './useAutoSync';
import { useAppStore } from '../store';
import { nextTick } from 'vue';

const Host = defineComponent({
  setup() {
    useAutoSync();
    return () => h('div');
  },
});

describe('composables/useAutoSync', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('局域网被动收件只查轻量状态，有更改才复核，关闭后等待在途接收结束，保持编辑不动', async () => {
    const store = useAppStore();
    const reset = vi.spyOn(store, 'resetImportedScriptAuthorizations').mockResolvedValue(undefined);
    const select = vi.spyOn(store, 'selectCharacter');
    const poll = vi.spyOn(syncApi, 'getLanReceiveState')
      .mockResolvedValueOnce({ active: true, receiving: false, receive_revision: 0 })
      .mockResolvedValueOnce({ active: true, receiving: false, receive_revision: 1 })
      .mockResolvedValueOnce({ active: false, receiving: false, receive_revision: 2 });
    vi.spyOn(syncApi, 'getSyncConfig').mockRejectedValue(new Error('未启用自动同步'));
    const wrapper = mount(Host);
    const status = (active: boolean, receiving: boolean, receive_revision: number) =>
      window.dispatchEvent(new CustomEvent('mori:sync-lan-status', { detail: { active, receiving, receive_revision } }));
    try {
      await vi.advanceTimersByTimeAsync(2_500);
      expect(poll).not.toHaveBeenCalled();
      status(true, false, 0);
      await vi.advanceTimersByTimeAsync(2_000);
      expect(reset).not.toHaveBeenCalled();
      window.dispatchEvent(new Event('focus'));
      await vi.advanceTimersByTimeAsync(1);
      expect(reset).toHaveBeenCalledOnce();
      status(false, true, 1);
      await vi.advanceTimersByTimeAsync(4_000);
      expect(reset).toHaveBeenCalledTimes(2);
      expect(select).not.toHaveBeenCalled();
      expect(poll).toHaveBeenCalledTimes(3);
    } finally { wrapper.unmount(); }
  });

  it('局域网状态连续失败停止自动重试，回到前台再核对，销毁后不继续调用', async () => {
    const store = useAppStore();
    vi.spyOn(store,'resetImportedScriptAuthorizations').mockResolvedValue(undefined);
    const poll = vi.spyOn(syncApi,'getLanReceiveState').mockRejectedValue(new Error('状态不可用'));
    vi.spyOn(syncApi,'getSyncConfig').mockRejectedValue(new Error('不可用'));
    const wrapper = mount(Host);
    window.dispatchEvent(new CustomEvent('mori:sync-lan-status', { detail: { active: true, receiving: false, receive_revision: 0 } }));
    await vi.advanceTimersByTimeAsync(60_000);
    expect(poll).toHaveBeenCalledTimes(3);
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(1);
    expect(poll).toHaveBeenCalledTimes(4);
    wrapper.unmount();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(poll).toHaveBeenCalledTimes(4);
  });

  it('取消待发送的推送，保存失败期间暂停，直到用户核对并重新读取偏好', async () => {
    const config = { auto_sync_enabled: true, cloud_logged_in: false, webdav_url: 'https://sync.invalid' };
    vi.spyOn(syncApi, 'getSyncConfig').mockResolvedValue({ config } as Awaited<ReturnType<typeof syncApi.getSyncConfig>>);
    const run = vi.spyOn(syncApi, 'runWebdavSync').mockResolvedValue({} as syncApi.SyncReport);
    const store = useAppStore();
    const host = mount(Host);
    const reply = async () => {
      store.generating = true;
      await nextTick();
      store.generating = false;
      await nextTick();
    };
    try {
      window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: config }));
      await reply();
      window.dispatchEvent(new Event('mori:sync-preferences-pending'));
      await vi.advanceTimersByTimeAsync(60_000);
      await reply();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(run).not.toHaveBeenCalled();
      window.dispatchEvent(new CustomEvent('mori:sync-preferences-confirmed', { detail: config }));
      await reply();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(run).toHaveBeenCalledTimes(1);
      expect(run).toHaveBeenCalledWith('push', 'merge');
    } finally {
      host.unmount();
    }
  });

  it('stays strictly opt-in when auto_sync_enabled is false', async () => {
    const getCfg = vi.spyOn(syncApi, 'getSyncConfig').mockResolvedValue({
      lan: { active: false, lan_url: '', pair_code: '', expires_at: '' },
      config: {
        webdav_url: '',
        webdav_username: '',
        has_password: false,
        webdav_e2ee_enabled: false,
        has_webdav_e2ee_passphrase: false,
        sync_media: false,
        device_name: 'Win',
        cloud_url: '',
        cloud_username: '',
        cloud_logged_in: false,
        cloud_last_rev: 0,
        auto_sync_enabled: false,
        scope: { ...syncApi.DEFAULT_SYNC_SCOPE },
        last_sync_at: null,
        last_sync_summary: '',
      },
    });
    const cloudSpy = vi.spyOn(syncApi, 'runCloudSync');
    const webdavSpy = vi.spyOn(syncApi, 'runWebdavSync');

    const wrapper = mount(Host);
    await vi.advanceTimersByTimeAsync(11_000);

    expect(getCfg).toHaveBeenCalledTimes(1);
    expect(cloudSpy).not.toHaveBeenCalled();
    expect(webdavSpy).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('回执中的字符串开关不能触发静默同步，也不会在缺失地址时继续调度', async () => {
    const check = vi.spyOn(syncApi, 'getSyncConfig').mockRejectedValue(new Error('测试停止读取'));
    const store = useAppStore();
    const host = mount(Host);
    const reply = async () => {
      store.generating = true;
      await nextTick();
      store.generating = false;
      await nextTick();
      await vi.advanceTimersByTimeAsync(50_000);
    };
    try {
      await vi.advanceTimersByTimeAsync(12_000);
      check.mockClear();
      for (const detail of [
        { auto_sync_enabled: 'false', cloud_logged_in: true },
        { auto_sync_enabled: true, cloud_logged_in: 'false' },
        { auto_sync_enabled: true, cloud_logged_in: true, cloud_url: '' },
        { auto_sync_enabled: true, cloud_logged_in: false },
      ]) {
        window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail }));
        await reply();
        expect(check).not.toHaveBeenCalled();
      }
    } finally {
      host.unmount();
    }
  });
});
