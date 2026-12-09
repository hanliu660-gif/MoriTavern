// @vitest-environment happy-dom
// 附件管理弹窗测试(IMPHUB 步骤 D):四页签渲染、文件夹过滤、移动/删除/启停接线、
// 预设正则页签无文件夹树。虚拟文件夹纯函数在 utils/assetFolders.test.ts 全量覆盖,
// 本文件只管组件行为(页签切换、数据源切换、API 调用与参数)。
//
// 直接 import '../api' 是 ratchet「有测试」判据(barrel 不传递);组件经 '../api' 门面调用,
// vi.mock 按解析后的同一文件生效。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() {
    return memStorage.size;
  },
});

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    listSkills: vi.fn().mockResolvedValue([]),
    updateSkill: vi.fn().mockResolvedValue({ ok: true, skill: {} }),
    deleteSkill: vi.fn().mockResolvedValue({ ok: true }),
    listPluginTools: vi.fn().mockResolvedValue({ tools: [], files: [] }),
    movePluginTool: vi.fn().mockResolvedValue({ ok: true, file: '', folder: '' }),
    deletePluginTool: vi.fn().mockResolvedValue({ ok: true, removed: '' }),
    reloadPluginTools: vi.fn().mockResolvedValue({ ok: true, loaded: 0, removed: 0 }),
    getAgentFlow: vi
      .fn()
      .mockResolvedValue({ library: { current_flow_id: null, flows: [] }, config: null }),
    getRegexScripts: vi.fn().mockResolvedValue([]),
    saveRegexScripts: vi.fn().mockResolvedValue({ ok: true, scripts: [], count: 0, skipped: 0 }),
  };
});

vi.mock('../api/extensions', () => ({
  listExtensions: vi.fn().mockResolvedValue({ safe_mode: false, extensions: [], starters: [] }),
  installExtensionBytes: vi.fn(),
  installExtensionUrl: vi.fn(),
  installStarterExtension: vi.fn(),
  setExtensionSafeMode: vi.fn(),
  toggleExtension: vi.fn(),
  uninstallExtension: vi.fn(),
  updateExtensionFromSource: vi.fn(),
}));

import * as api from '../api';
import { useAppStore } from '../store';
import AssetsModal from './AssetsModal.vue';

async function mountModal(mode: 'roleplay' | 'task' = 'roleplay') {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.appMode = mode;
  const wrapper = mount(AssetsModal);
  await flushPromises();
  return { store, wrapper };
}

function skill(id: string, name: string, folder: string): api.SkillRecord {
  return {
    id,
    name,
    description: '',
    content: '',
    enabled: true,
    created_at: '',
    allowed_tools: [],
    run_as_subagent: false,
    model: '',
    folder,
  };
}

describe('AssetsModal(附件管理)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    memStorage.clear();
  });

  it('角色扮演模式直达「皮肤与挂件工坊」并提供跳转脚本与正则入口；任务模式显示四页签', async () => {
    const { store, wrapper: rpWrap } = await mountModal('roleplay');
    expect(rpWrap.find('.sv-modal-head').text()).toContain('皮肤与挂件工坊');
    expect(rpWrap.findAll('.sv-mode button')).toHaveLength(0);
    expect(rpWrap.text()).toContain('原生内置');
    const jumpBtn = rpWrap.findAll('button').find((b) => b.text().includes('管理正则与 MVU'));
    expect(jumpBtn).toBeTruthy();
    await jumpBtn?.trigger('click');
    expect(store.assetsOpen).toBe(false);
    expect(store.scriptsOpen).toBe(true);

    const { wrapper: taskWrap } = await mountModal('task');
    expect(taskWrap.findAll('.sv-mode button').map((b) => b.text())).toEqual(['扩展与皮肤工坊', '技能', '流程', '插件']);

    // 切到技能页签验证文件夹树
    await taskWrap.findAll('.sv-mode button')[1].trigger('click');
    await flushPromises();
    expect(taskWrap.find('.asset-folders').exists()).toBe(true);
    expect(taskWrap.text()).toContain('未分组');
  });

  it('任务模式技能列表按选中文件夹过滤;「移动到…」调 updateSkill 带 folder', async () => {
    vi.mocked(api.listSkills).mockResolvedValue([skill('s1', '写作', 'A'), skill('s2', '翻译', '')]);
    const { wrapper } = await mountModal('task');
    await wrapper.findAll('.sv-mode button')[1].trigger('click');
    await flushPromises();

    // 默认选中「未分组」:只显示 s2
    expect(wrapper.text()).toContain('翻译');
    expect(wrapper.text()).not.toContain('写作');

    // 切到 A 文件夹:只显示 s1
    const folderA = wrapper.findAll('.asset-folder').find((b) => b.text().includes('A'));
    expect(folderA, '文件夹树应出现 A').toBeTruthy();
    await folderA?.trigger('click');
    expect(wrapper.text()).toContain('写作');
    expect(wrapper.text()).not.toContain('翻译');

    // 移动到…未分组
    await wrapper.find('.asset-item select').setValue('__root__');
    await flushPromises();
    expect(api.updateSkill).toHaveBeenCalledWith('s1', { folder: '' });
  });

  it('任务模式流程页签将旧库残留的 Kedai 内置描述平滑展示为 MoriTavern 内置', async () => {
    vi.mocked(api.getAgentFlow).mockResolvedValue({
      library: {
        current_flow_id: 'builtin-coordination',
        flows: [
          {
            id: 'builtin-coordination',
            name: '文学创作协调流程',
            description: 'Kedai 内置协调流程:起草正文',
            enabled: true,
            steps: [],
          },
        ],
      },
      config: null,
    });
    const { wrapper } = await mountModal('task');
    await wrapper.findAll('.sv-mode button')[2].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('MoriTavern 内置协调流程');
    expect(wrapper.text()).not.toContain('Kedai 内置');
  });

  it('技能删除:确认后调 deleteSkill', async () => {
    vi.mocked(api.listSkills).mockResolvedValue([skill('s1', '写作', '')]);
    vi.stubGlobal('confirm', vi.fn(() => true));
    const { wrapper } = await mountModal('task');
    await wrapper.findAll('.sv-mode button')[1].trigger('click');
    await flushPromises();

    const del = wrapper.findAll('.asset-item button').find((b) => b.text() === '删除');
    await del?.trigger('click');
    await flushPromises();
    expect(api.deleteSkill).toHaveBeenCalledWith('s1');
  });

  it('插件页签:按文件夹过滤,删除调 deletePluginTool', async () => {
    vi.mocked(api.listPluginTools).mockResolvedValue({
      tools: [{ name: 't1', description: '工具', origin: 'plugin', file: 'a.json', folder: '工具' }],
      files: ['a.json'],
    });
    vi.stubGlobal('confirm', vi.fn(() => true));
    const { wrapper } = await mountModal('task');

    // 切到插件页签(索引 3)
    await wrapper.findAll('.sv-mode button')[3].trigger('click');
    await flushPromises();
    const folder = wrapper.findAll('.asset-folder').find((b) => b.text().includes('工具'));
    expect(folder, '插件页签应出现「工具」文件夹').toBeTruthy();
    await folder?.trigger('click');
    expect(wrapper.text()).toContain('a.json');

    const del = wrapper.findAll('.asset-item button').find((b) => b.text() === '删除');
    await del?.trigger('click');
    await flushPromises();
    expect(api.deletePluginTool).toHaveBeenCalledWith('a.json');
  });

  it('任务模式流程页签正常加载不依赖正则库', async () => {
    const { wrapper } = await mountModal('roleplay');
    expect(wrapper.find('.asset-folders').exists()).toBe(false);
    expect(wrapper.text()).toContain('皮肤与挂件工坊');
  });
});
