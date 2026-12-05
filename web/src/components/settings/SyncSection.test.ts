// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import SyncSection from './SyncSection.vue';

vi.mock('../../api/sync', () => ({
  getSyncConfig: vi.fn().mockResolvedValue({
    config: {
      webdav_url: 'https://dav.example.com/kedai',
      webdav_username: 'alice',
      has_password: true,
      sync_media: true,
      device_name: 'PC',
      last_sync_at: null,
      last_sync_summary: '',
    },
    lan: { active: false, lan_url: '', pair_code: '', expires_at: '' },
  }),
  startLanSyncHost: vi.fn().mockResolvedValue({
    active: true,
    lan_url: 'http://192.168.1.5:51234',
    pair_code: '654321',
    expires_at: '2026-12-05T12:10:00Z',
  }),
  stopLanSyncHost: vi.fn().mockResolvedValue({
    active: false,
    lan_url: '',
    pair_code: '',
    expires_at: '',
  }),
  runLanSync: vi.fn(),
  saveSyncConfig: vi.fn(),
  testWebdavSync: vi.fn(),
  runWebdavSync: vi.fn(),
}));

describe('SyncSection', () => {
  it('支持开启局域网同步主机展示地址与配对码，并可切到 WebDAV 分页', async () => {
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection, { props: { show: true } });
    await vi.waitFor(() => expect(wrapper.text()).toContain('开启局域网同步主机'));

    const startBtn = wrapper.find('button.sv-btn.primary');
    await vi.waitFor(() => expect(startBtn.attributes('disabled')).toBeUndefined());

    await startBtn.trigger('click');
    await vi.waitFor(() => expect(wrapper.text()).toContain('http://192.168.1.5:51234'));
    expect(wrapper.text()).toContain('654321');

    const tabs = wrapper.findAll('.kd-sync-tab');
    await tabs[1].trigger('click');
    expect(wrapper.text()).toContain('标准 WebDAV 同步');
  });
});
