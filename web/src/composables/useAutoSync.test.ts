// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import * as syncApi from '../api/sync';
import { useAutoSync } from './useAutoSync';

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
});
