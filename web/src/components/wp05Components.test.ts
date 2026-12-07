// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import * as extApi from '../api/extensions';
import * as kedaiApi from '../api/kedaiMigrate';
import * as healthApi from '../api/health';
import * as appUpdateApi from '../api/appUpdate';
import ExtensionHubTab from './ExtensionHubTab.vue';
import ExtensionWidgetModal from './ExtensionWidgetModal.vue';
import KedaiMigrateTab from './KedaiMigrateTab.vue';
import UpdatesSection from './settings/UpdatesSection.vue';

describe('WP-05 新增前端组件冒烟与契约测试', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('ExtensionWidgetModal 打开时加载扩展入口 HTML 并隔离在 sandbox iframe 中', async () => {
    vi.spyOn(extApi, 'getExtensionEntry').mockResolvedValue({
      ok: true,
      entry: { id: 'demo-w', name: '演示挂件', kind: 'widget', html: '<p>Hello Widget</p>' },
    });
    const wrapper = mount(ExtensionWidgetModal, {
      props: { open: true, extensionId: 'demo-w' },
    });
    await flushPromises();
    expect(wrapper.text()).toContain('演示挂件');
    const iframe = wrapper.find('iframe');
    expect(iframe.exists()).toBe(true);
    expect(iframe.attributes('sandbox')).toBe('allow-scripts');
    wrapper.unmount();
  });

  it('ExtensionHubTab 挂载时拉取扩展工坊列表与官方示例包', async () => {
    const listSpy = vi.spyOn(extApi, 'listExtensions').mockResolvedValue({
      ok: true,
      safe_mode: false,
      trusted_origins: [],
      extensions: [],
      starters: [
        {
          id: 'starter-theme',
          name: '示例皮肤',
          kind: 'theme',
          description: '轻量示例',
        },
      ],
    });
    const wrapper = mount(ExtensionHubTab);
    await flushPromises();
    expect(listSpy).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain('示例皮肤');
    wrapper.unmount();
  });

  it('KedaiMigrateTab 挂载时自动探测本机 Kedai 目录并展示候选项', async () => {
    const detectSpy = vi.spyOn(kedaiApi, 'detectLocalKedaiInstalls').mockResolvedValue([
      {
        label: 'Kedai 默认目录',
        path: 'C:\\mock\\kedai\\data',
        characters: 4,
        sessions: 12,
        messages: 300,
        global_total_tokens: 50000,
        db_size_bytes: 204800,
      },
    ]);
    const wrapper = mount(KedaiMigrateTab);
    await flushPromises();
    expect(detectSpy).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain('Kedai 默认目录');
    wrapper.unmount();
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
