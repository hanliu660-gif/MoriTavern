// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import SyncSection from './SyncSection.vue';
import { formatBytes, stripHttpScheme, useSyncController } from './sync/useSyncController';

vi.mock('../../api/sync', () => ({
  DEFAULT_SYNC_SCOPE: {
    characters_worldbooks: true,
    chats_and_usage: true,
    memory: true,
    configs: true,
    avatars: true,
    gallery_images: false,
  },
  getSyncConfig: vi.fn().mockResolvedValue({
    config: {
      webdav_url: 'https://dav.example.com/kedai',
      webdav_username: 'alice',
      has_password: true,
      webdav_e2ee_enabled: false,
      has_webdav_e2ee_passphrase: false,
      sync_media: true,
      device_name: 'PC',
      cloud_url: '',
      cloud_username: '',
      cloud_logged_in: false,
      cloud_last_rev: 0,
      auto_sync_enabled: false,
      scope: {
        characters_worldbooks: true,
        chats_and_usage: true,
        memory: true,
        configs: true,
        avatars: true,
        gallery_images: false,
      },
      last_sync_at: null,
      last_sync_summary: '',
    },
    lan: { active: false, lan_url: '', lan_urls: [], pair_code: '', expires_at: '' },
  }),
  getCloudInfo: vi.fn(),
  getCloudMeta: vi.fn(),
  loginCloudAccount: vi.fn(),
  logoutCloudAccount: vi.fn(),
  recoverCloudAccount: vi.fn(),
  registerCloudAccount: vi.fn(),
  runCloudSync: vi.fn(),
  clearCloudMedia: vi.fn(),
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
    // 默认首屏为「自建云账号」，切到第 2 个页签「局域网直连」触发自动发现
    const tabs = wrapper.findAll('.kd-sync-tab');
    await tabs[1].trigger('click');
    await vi.waitFor(() => expect(wrapper.text()).toContain('千夏的电脑'));

    const peerBtn = wrapper.find('.kd-peer-item');
    await peerBtn.trigger('click');
    const hostInput = wrapper.find('input[placeholder*="免填 http://"]');
    expect((hostInput.element as HTMLInputElement).value).toBe('192.168.1.8:57081');

    const startBtn = wrapper.findAll('button').find((b) => b.text().includes('开启局域网同步主机'));
    expect(startBtn).toBeDefined();
    await vi.waitFor(() => expect(startBtn?.attributes('disabled')).toBeUndefined());

    await startBtn?.trigger('click');
    await vi.waitFor(() => expect(wrapper.text()).toContain('192.168.1.5:51234'));
    expect(wrapper.text()).toContain('654321');
    expect(wrapper.text()).toContain('多网卡切换');

    await tabs[2].trigger('click');
    expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步');
  });

  it('useSyncController 辅助函数正确去除协议前缀并格式化字节大小', () => {
    expect(stripHttpScheme('http://192.168.1.5:51234')).toBe('192.168.1.5:51234');
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(2048)).toBe('2.0 KB');
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.0 MB');
    expect(typeof useSyncController).toBe('function');
  });
});
