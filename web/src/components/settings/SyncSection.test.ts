// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import SyncSection from './SyncSection.vue';
import CloudAccount from './sync/CloudAccount.vue';
import WebdavSettings from './sync/WebdavSettings.vue';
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
      revision: 'r1',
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

    expect(wrapper.text()).toContain('预设库、单卡绑定');
    expect(wrapper.text()).toContain('角色文件');
    expect(wrapper.text()).toContain('小手机日记');
    expect(wrapper.text()).toContain('脚本授权留在本机');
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
    await vi.waitFor(() => expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步'));
  });

  it('同步页签与云账号操作随当前选择更新可访问状态', async () => {
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      const tabs = wrapper.findAll('.kd-sync-tab');
      for (const tab of [tabs[2], tabs[1], tabs[0]]) {
        await tab.trigger('click');
        expect(tab.attributes('aria-selected')).toBe('true');
        expect(wrapper.findAll('.kd-sync-tab[aria-selected="true"]')).toHaveLength(1);
      }
      const auth = wrapper.findAll('.kd-auth-mode-row button');
      expect(auth.map((button) => button.text())).toEqual(['登录已有账号', '注册新账号', '忘记密码（恢复密钥）']);
      for (const button of auth) {
        await button.trigger('click');
        expect(button.attributes('aria-pressed')).toBe('true');
        expect(wrapper.findAll('.kd-auth-mode-row [aria-pressed="true"]')).toHaveLength(1);
      }
    } finally {
      wrapper.unmount();
    }
  });

  it('镜像确认保留已选范围和覆盖告警，取消推送或拉取都不执行', async () => {
    const feedback = await import('../../composables/useFeedback');
    const { runWebdavSync } = await import('../../api/sync');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(false);
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      await flushPromises();
      await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
      await vi.waitFor(() => expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步'));
      const buttons = wrapper.findAll('.kd-mirror-box button');
      expect(buttons).toHaveLength(2);
      for (const [i, button] of buttons.entries()) {
        await button.trigger('click');
        await flushPromises();
        const options = confirm.mock.calls[i][0];
        if (typeof options === 'string') throw new Error('镜像确认必须提供完整的覆盖告警');
        expect(options.danger).toBe(true);
        expect(options.title).toContain(i ? '覆盖本机' : '覆盖WebDAV 云端');
        expect(options.message).toContain('角色卡、角色文件与世界书、会话、小手机与用量、记忆与压缩、预设与便携配置、头像');
        expect(options.message).not.toContain('画廊');
        expect(options.message).toContain('可能被删除');
        expect(options.message).toContain(i ? '自动备份本机数据库' : '目标端已有备份');
      }
      expect(runWebdavSync).not.toHaveBeenCalled();
    } finally {
      confirm.mockRestore();
      wrapper.unmount();
    }
  });

  it('六个同步范围逐项保存，媒体开关只跟随头像与画廊', async () => {
    const { getSyncConfig, saveSyncConfig } = await import('../../api/sync');
    const { config } = await getSyncConfig();
    const scope = { ...config.scope };
    vi.mocked(saveSyncConfig).mockImplementation(async (payload) => ({
      ...config, scope: { ...config.scope, ...payload.scope },
    }));
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      await flushPromises();
      expect(wrapper.findAll('.kd-scope-grid input')).toHaveLength(6);
      const inputs = wrapper.findAll('.kd-scope-grid input');
      const keys = ['characters_worldbooks', 'chats_and_usage', 'memory', 'configs', 'avatars', 'gallery_images'] as const;
      for (const [i, key] of keys.entries()) {
        expect((inputs[i].element as HTMLInputElement).checked).toBe(scope[key]);
        scope[key] = !scope[key];
        await inputs[i].setValue(scope[key]);
        await flushPromises();
        expect(saveSyncConfig).toHaveBeenLastCalledWith({
          expected_revision: 'r1',
          scope: { ...scope }, auto_sync_enabled: false, sync_media: scope.avatars || scope.gallery_images,
        });
      }
    } finally {
      wrapper.unmount();
      vi.mocked(saveSyncConfig).mockReset();
    }
  });

  it('保存未完成或失败时禁止确认镜像，重试成功后仅使用回执的范围与修订号', async () => {
    const sync = await import('../../api/sync');
    const feedback = await import('../../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const { config } = await sync.getSyncConfig();
    const scope = { ...config.scope, chats_and_usage: false };
    let reject!: () => void;
    vi.mocked(sync.saveSyncConfig).mockImplementationOnce(() => new Promise((_, fail) => {
      reject = () => fail(new Error('写入失败'));
    })).mockResolvedValueOnce({ ...config, revision: 'r2', scope });
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      await flushPromises();
      await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
      await vi.waitFor(() => expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步'));
      const action = () => wrapper.findAll('.kd-mirror-box button')[0];
      const input = wrapper.findAll('.kd-scope-grid input')[1];
      await input.setValue(false);
      expect(action().attributes('disabled')).toBeDefined();
      expect(input.attributes('disabled')).toBeDefined();
      reject();
      await flushPromises();
      expect(action().attributes('disabled')).toBeDefined();
      expect(confirm).not.toHaveBeenCalled();
      const retry = wrapper.findAll('button').find(b => b.text().includes('重试保存'));
      expect(retry).toBeDefined();
      await retry!.trigger('click');
      await flushPromises();
      expect(action().attributes('disabled')).toBeUndefined();
      await action().trigger('click');
      await flushPromises();
      expect(confirm.mock.calls[0][0]).not.toMatchObject({message: expect.stringContaining('会话')});
      expect(sync.runWebdavSync).toHaveBeenCalledWith('push', 'mirror', { revision: 'r2', scope });
    } finally {
      confirm.mockRestore();
      wrapper.unmount();
      vi.mocked(sync.saveSyncConfig).mockReset();
      vi.mocked(sync.runWebdavSync).mockReset();
    }
  });

  it('useSyncController 辅助函数正确去除协议前缀并格式化字节大小', () => {
    expect(stripHttpScheme('http://192.168.1.5:51234')).toBe('192.168.1.5:51234');
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(2048)).toBe('2.0 KB');
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.0 MB');
    expect(typeof useSyncController).toBe('function');
  });

  it('另一窗口修改范围后拒绝重复镜像，重新读取并再次确认才允许继续', async () => {
    const sync = await import('../../api/sync');
    const feedback = await import('../../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    vi.mocked(sync.runWebdavSync).mockRejectedValueOnce(Object.assign(new Error('范围已变化'), { status: 409 }));
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      await flushPromises();
      await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
      await vi.waitFor(() => expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步'));
      const action = () => wrapper.findAll('.kd-mirror-box button')[1];
      await action().trigger('click');
      await flushPromises();
      expect(action().attributes('disabled')).toBeDefined();
      expect(sync.runWebdavSync).toHaveBeenCalledTimes(1);
      const reload = wrapper.findAll('button').find(b => b.text().includes('重新读取'));
      expect(reload).toBeDefined();
      await reload!.trigger('click');
      await flushPromises();
      expect(action().attributes('disabled')).toBeUndefined();
      expect(sync.runWebdavSync).toHaveBeenCalledTimes(1);
      expect(confirm).toHaveBeenCalledTimes(1);
    } finally {
      confirm.mockRestore();
      wrapper.unmount();
      vi.mocked(sync.runWebdavSync).mockReset();
    }
  });

  it('表单中改过 WebDAV 目的地但尚未保存时不会覆盖旧站点', async () => {
    const sync = await import('../../api/sync');
    const feedback = await import('../../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    setActivePinia(createPinia());
    const wrapper = mount(SyncSection);
    try {
      await flushPromises();
      await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
      await vi.waitFor(() => expect(wrapper.text()).toContain('标准 / 加密 WebDAV 同步'));
      const address = wrapper.findAll('input[type="text"]').find(input =>
        (input.element as HTMLInputElement).value.startsWith('https://dav.example.com'));
      expect(address).toBeDefined();
      await address!.setValue('https://new.example.com');
      const run = async (label: string) => {
        await wrapper.findAll('button').find(b => b.text().includes(label))!.trigger('click');
        await flushPromises();
      };
      await run('测试连接');
      await run('WebDAV → 本机');
      vi.mocked(sync.saveSyncConfig).mockRejectedValueOnce(new Error('写入失败'));
      await run('保存配置');
      await run('测试连接');
      await run('WebDAV → 本机');
      expect(sync.testWebdavSync).not.toHaveBeenCalled();
      await wrapper.findAll('.kd-mirror-box button')[0].trigger('click');
      await flushPromises();
      expect(sync.runWebdavSync).not.toHaveBeenCalled();
      expect(confirm).not.toHaveBeenCalled();
      expect(wrapper.text()).toContain('先保存 WebDAV');
    } finally {
      confirm.mockRestore();
      wrapper.unmount();
      vi.mocked(sync.runWebdavSync).mockReset();
    }
  });
});

it('局域网直达优先于已记住的方式，手动切换后下次普通打开恢复选择', async () => {
  setActivePinia(createPinia());
  const { useAppStore } = await import('../../store');
  const store = useAppStore();
  store.openSettingsAt('sync', 'lan');
  const wrapper = mount(SyncSection, { props: { show: true } });
  expect(wrapper.findAll('.kd-sync-tab')[1].classes()).toContain('active');
  expect(wrapper.text()).toContain('对方设备 → 本机');
  await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
  wrapper.unmount();
  store.openSettingsAt('sync');
  const again = mount(SyncSection, { props: { show: true } });
  expect(again.findAll('.kd-sync-tab')[2].classes()).toContain('active');
  again.unmount();
});

it('WebDAV 只在打开时加载，切回云端后仍保留未提交的目的地，不重复读取配置', async () => {
  const api = await import('../../api/sync');
  setActivePinia(createPinia());
  localStorage.removeItem('mori:sync-tab');
  const read = vi.mocked(api.getSyncConfig);
  read.mockClear();
  const wrapper = mount(SyncSection);
  try {
    await flushPromises();
    const tabs = wrapper.findAll('.kd-sync-tab');
    expect(wrapper.find('.kd-webdav').exists()).toBe(false);
    await tabs[2].trigger('click');
    await vi.waitFor(() => expect(wrapper.find('.kd-webdav').exists()).toBe(true));
    expect(wrapper.findComponent(WebdavSettings).exists()).toBe(true);
    const field = () => wrapper.get<HTMLInputElement>('.kd-webdav input[type="text"]');
    await field().setValue('https://files.invalid/new');
    await tabs[0].trigger('click');
    expect(wrapper.find('.kd-webdav').exists()).toBe(false);
    expect(wrapper.findComponent(WebdavSettings).exists()).toBe(false);
    await tabs[2].trigger('click');
    await vi.waitFor(() => expect(field().element.value).toBe('https://files.invalid/new'));
    expect(read).toHaveBeenCalledOnce();
  } finally {
    wrapper.unmount();
    localStorage.removeItem('mori:sync-tab');
  }
});

it('已登录的云端配额只在云账号页显示，首次装入和主动刷新各请求一次', async () => {
  localStorage.setItem('mori:sync-tab', 'cloud');
  const { getSyncConfig, getCloudMeta } = await import('../../api/sync');
  const initial = await getSyncConfig();
  vi.mocked(getSyncConfig).mockResolvedValueOnce({
    ...initial,
    config: { ...initial.config, cloud_logged_in: true, cloud_username: 'unit-cloud' },
  });
  const meta = {
    username: 'unit-cloud', rev: 5, snapshot_bytes: 2048, media_bytes: 1024, media_count: 1,
    used_bytes: 3072, quota_bytes: 4096,
  };
  const read = vi.mocked(getCloudMeta).mockClear().mockResolvedValueOnce(meta)
    .mockResolvedValueOnce({ ...meta, media_bytes: 2048, used_bytes: 4096, rev: 6 });
  setActivePinia(createPinia());
  const wrapper = mount(SyncSection);
  try {
    const progress = '[role="progressbar"][aria-label="云端加密空间占用"]';
    await vi.waitFor(() => expect(wrapper.find(progress).exists()).toBe(true));
    expect(wrapper.findComponent(CloudAccount).exists()).toBe(true);
    const account = wrapper.get('.kd-cloud-account');
    expect(account.text()).toContain('一键双向加密同步');
    expect(account.text()).toContain('退出登录');
    expect(account.text()).toContain('镜像推送（以本机为准）');
    expect(account.text()).toContain('镜像拉取（以云端为准）');
    expect(wrapper.text()).toContain('@unit-cloud');
    expect(wrapper.text()).toContain('版本 r5');
    expect(wrapper.text()).toContain('文本快照 2.0 KB');
    expect(wrapper.get(progress).attributes('aria-valuenow')).toBe('75');
    expect(wrapper.get('.kd-quota-fill').classes()).toContain('warn');
    expect(read).toHaveBeenCalledOnce();
    const refresh = wrapper.findAll('button').find(button => button.text() === '刷新配额');
    if (!refresh) throw new Error('未找到配额刷新按钮');
    await refresh.trigger('click');
    await flushPromises();
    expect(wrapper.get(progress).attributes('aria-valuenow')).toBe('100');
    expect(wrapper.get('.kd-quota-fill').classes()).toContain('danger');
    expect(wrapper.text()).toContain('版本 r6');
    await wrapper.findAll('.kd-sync-tab')[2].trigger('click');
    expect(wrapper.findComponent(CloudAccount).exists()).toBe(false);
    expect(wrapper.find(progress).exists()).toBe(false);
    expect(read).toHaveBeenCalledTimes(2);
  } finally {
    wrapper.unmount();
    localStorage.removeItem('mori:sync-tab');
  }
});

it('同步设置回执不完整时禁止保存与同步，重新读取完好配置后才恢复操作', async () => {
  const sync = await import('../../api/sync');
  localStorage.setItem('mori:sync-tab', 'webdav');
  vi.mocked(sync.getSyncConfig).mockRejectedValueOnce(new Error('同步设置回执不完整，请重新读取。'));
  vi.mocked(sync.saveSyncConfig).mockClear();
  vi.mocked(sync.runWebdavSync).mockClear();
  vi.mocked(sync.testWebdavSync).mockClear();
  setActivePinia(createPinia());
  const wrapper = mount(SyncSection);
  const action = (name: string) => {
    const button = wrapper.findAll('button').find(candidate => candidate.text() === name);
    if (!button) throw new Error('未找到操作 ' + name);
    return button;
  };
  try {
    await vi.waitFor(() => expect(wrapper.find('.kd-webdav').exists()).toBe(true));
    expect(wrapper.text()).toContain('同步设置回执不完整');
    for (const name of ['保存配置', '测试连接', 'WebDAV → 本机（拉取）']) {
      expect(action(name).attributes('disabled')).toBeDefined();
      await action(name).trigger('click');
    }
    expect(sync.saveSyncConfig).not.toHaveBeenCalled();
    expect(sync.runWebdavSync).not.toHaveBeenCalled();
    expect(sync.testWebdavSync).not.toHaveBeenCalled();
    await action('重新读取已保存的设置').trigger('click');
    await flushPromises();
    expect(wrapper.text()).not.toContain('同步设置回执不完整');
    expect(action('保存配置').attributes('disabled')).toBeUndefined();
    expect(action('测试连接').attributes('disabled')).toBeUndefined();
    expect(wrapper.get<HTMLInputElement>('.kd-webdav input[type="text"]').element.value).not.toBe('');
  } finally {
    wrapper.unmount();
    localStorage.removeItem('mori:sync-tab');
  }
});

it('WebDAV 保存回执不完整时保留当前输入，禁止重交，要求核对后重新读取', async () => {
  const sync = await import('../../api/sync');
  localStorage.setItem('mori:sync-tab', 'webdav');
  vi.mocked(sync.saveSyncConfig).mockClear().mockRejectedValueOnce(
    Object.assign(new Error('同步设置回执不完整'), { requiresSyncReload: true }),
  );
  setActivePinia(createPinia());
  const wrapper = mount(SyncSection);
  try {
    await vi.waitFor(() => expect(wrapper.find('.kd-webdav').exists()).toBe(true));
    const field = wrapper.get<HTMLInputElement>('.kd-webdav input[type="text"]');
    await field.setValue('local-unit');
    const save = wrapper.findAll('button').find(button => button.text() === '保存配置');
    if (!save) throw new Error('未找到保存配置按钮');
    await save.trigger('click');
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain('同步设置回执不完整');
    expect(wrapper.get('[role="alert"]').text()).toContain('重新读取已保存的设置');
    expect(field.element.value).toBe('local-unit');
    expect(save.attributes('disabled')).toBeDefined();
    await save.trigger('click');
    expect(sync.saveSyncConfig).toHaveBeenCalledOnce();
  } finally {
    wrapper.unmount();
    localStorage.removeItem('mori:sync-tab');
  }
});
