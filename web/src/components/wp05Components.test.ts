// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import * as healthApi from '../api/health';
import * as appUpdateApi from '../api/appUpdate';
import UpdatesSection from './settings/UpdatesSection.vue';

describe('WP-05 新增前端组件冒烟与契约测试', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('UpdatesSection 挂载时拉取健康版本号、应用更新与热补丁状态', async () => {
    vi.spyOn(healthApi, 'health').mockResolvedValue({
      ok: true,
      ts: 1700000000,
      version: '0.4.11',
      build_id: 'abcd1234',
      build_time: '1700000000',
    });
    vi.spyOn(appUpdateApi, 'getAppUpdateStatus').mockResolvedValue({
      platform: 'windows',
      can_apply_in_app: true,
      capability_note: null,
      phase: 'idle',
      version: null,
      file_name: null,
      downloaded_bytes: 0,
      total_bytes: null,
      percent: 0,
      speed_bps: 0,
      expected_sha256: null,
      verified_sha256: null,
      message: null,
      error: null,
    });
    vi.spyOn(appUpdateApi, 'getWebPatchStatus').mockResolvedValue({
      active: true,
      base_core: '0.4.11',
      patch_version: '0.4.11.20',
      sha256: 'deadbeef',
      applied_at: '2026-12-08T03:28:00Z',
      file_count: 12,
    });

    const wrapper = mount(UpdatesSection, { props: { show: true } });
    await flushPromises();
    expect(wrapper.text()).toContain('0.4.11.20');
    wrapper.unmount();
  });
});
