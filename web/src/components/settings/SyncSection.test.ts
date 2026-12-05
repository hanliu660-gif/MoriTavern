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
    lan: { active: false, lan_url: '', lan_urls: [], pair_code: '', expires_at: '' },
  }),
  discoverLanSyncPeers: vi.fn().mockResolvedValue([
    {
      host_id: 'h-pc-1',
      device_name: '千夏的电脑',
      ip: '192.168.1.8',
      port: 57081,
      url: 'http://192.168.1.8:57081',
      same_machine: false,
    },
  ]),
  startLanSyncHost: vi.fn().mockResolvedValue({
    active: true,
    lan_url: 'http://192.168.1.5:51234',
    lan_urls: ['http://192.168.1.5:51234', 'http://10.0.0.5:51234'],
    pair_code: '654321',
    expires_at: '2026-12-05T12:10:00Z',
  }),
  stopLanSyncHost: vi.fn().mockResolvedValue({
    active: false,
    lan_url: '',
    lan_urls: [],
    pair_code: '',
    expires_at: '',
  }),
  runLanSync: vi.fn(),
  saveSyncConfig: vi.fn(),
  testWebdavSync: vi.fn(),
  runWebdavSync: vi.fn(),
}));

describe('SyncSection', () => {
  it('支持自动发现附近局域网设备并一键选用，且主机展示免 http:// 地址', async () => {
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection, { props: { show: true } });
    await vi.waitFor(() => expect(wrapper.text()).toContain('千夏的电脑'));

    const peerBtn = wrapper.find('.kd-peer-item');
    await peerBtn.trigger('click');
    const hostInput = wrapper.find('input[placeholder*="免填 http://"]');
    expect((hostInput.element as HTMLInputElement).value).toBe('192.168.1.8:57081');

    const startBtn = wrapper.find('button.sv-btn.primary');
    await vi.waitFor(() => expect(startBtn.attributes('disabled')).toBeUndefined());

    await startBtn.trigger('click');
    await vi.waitFor(() => expect(wrapper.text()).toContain('192.168.1.5:51234'));
    expect(wrapper.text()).toContain('654321');
    expect(wrapper.text()).toContain('多网卡切换');

    const tabs = wrapper.findAll('.kd-sync-tab');
    await tabs[1].trigger('click');
    expect(wrapper.text()).toContain('标准 WebDAV 同步');
  });
});
