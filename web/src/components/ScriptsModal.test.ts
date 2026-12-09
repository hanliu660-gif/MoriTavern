// @vitest-environment happy-dom
// ScriptsModal + ScriptsRegexTab + ScriptsMvuTab 三页签组件测试：
// 覆盖默认首屏「正则」三层聚合开关、页签 2「MVU 变量」树形展示、页签 3「酒馆脚本」树加载与空态。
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
  get length() { return memStorage.size; },
});

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    getScriptTree: vi.fn().mockResolvedValue([]),
    saveScriptTree: vi.fn().mockResolvedValue(undefined),
    getRegexScripts: vi.fn().mockResolvedValue([]),
    saveRegexScripts: vi.fn().mockResolvedValue({ scripts: [], count: 0, skipped: 0 }),
    getActivePresetRegexScripts: vi.fn().mockResolvedValue([]),
  };
});

import * as api from '../api';
import { useAppStore } from '../store';
import ScriptsModal from './ScriptsModal.vue';
import ScriptsRegexTab from './ScriptsRegexTab.vue';
import ScriptsMvuTab from './ScriptsMvuTab.vue';

async function mountModal() {
  setActivePinia(createPinia());
  const store = useAppStore();
  const wrapper = mount(ScriptsModal);
  await flushPromises();
  return { store, wrapper };
}

describe('ScriptsModal 三页签总控（正则 / MVU / 酒馆脚本）', () => {
  beforeEach(() => {
    memStorage.clear();
    vi.clearAllMocks();
  });

  it('挂载默认落在「正则」页签，聚合展示全局/预设/角色卡三层正则并支持开关全局正则', async () => {
    vi.mocked(api.getRegexScripts).mockResolvedValue([
      {
        id: 'g1',
        script_name: '去星号全局',
        find_regex: '\\*',
        replace_string: '',
        markdown_only: true,
        enabled: true,
      },
    ]);
    vi.mocked(api.getActivePresetRegexScripts).mockResolvedValue([
      {
        id: 'p1',
        script_name: '预设思维链折叠',
        find_regex: '<think>',
        replace_string: '',
        markdown_only: true,
        enabled: true,
      },
    ]);
    vi.mocked(api.saveRegexScripts).mockResolvedValue({
      scripts: [
        {
          id: 'g1',
          script_name: '去星号全局',
          find_regex: '\\*',
          replace_string: '',
          markdown_only: true,
          enabled: false,
        },
      ],
      count: 1,
      skipped: 0,
    });

    setActivePinia(createPinia());
    const store = useAppStore();
    store.characters = [
      {
        id: 'c1',
        name: 'c1.png',
        chara_name: '雨宫悠奈',
        description: '',
        file_path: 'c1.png',
        avatar_path: null,
        created_at: '2026-12-09T00:00:00Z',
        regex_scripts: [
          {
            id: 'c-rx-1',
            script_name: '角色状态栏美化',
            find_regex: '<status>',
            replace_string: '',
            markdown_only: true,
            enabled: true,
          },
        ],
      },
    ];
    store.currentCharacterId = 'c1';

    const wrapper = mount(ScriptsModal);
    await flushPromises();

    expect(wrapper.find('.sv-modal-head').text()).toContain('脚本与正则');
    expect(wrapper.findComponent(ScriptsRegexTab).exists()).toBe(true);
    expect(wrapper.text()).toContain('去星号全局');
    expect(wrapper.text()).toContain('预设思维链折叠');
    expect(wrapper.text()).toContain('角色状态栏美化');

    const toggle = wrapper.find('button.rx-switch');
    expect(toggle.exists()).toBe(true);
    await toggle.trigger('click');
    await flushPromises();
    expect(api.saveRegexScripts).toHaveBeenCalledTimes(1);
    const payload = vi.mocked(api.saveRegexScripts).mock.calls[0]?.[0] as api.RegexScript[];
    expect(payload[0]?.enabled).toBe(false);
  });

  it('切到「MVU 变量」页签可视化渲染 stat_data 与 [值, 原因] 包装结构', async () => {
    const { store, wrapper } = await mountModal();
    store.currentSessionId = 's1';
    store.mvuVariables = {
      stat_data: {
        好感度: { 雨宫悠奈: [68, '刚聊得很开心'] },
      },
      display_data: {},
      delta_data: {},
      schema: { type: 'object', properties: {} },
      initialized_lorebooks: { rain_house: [] },
    };
    await wrapper.vm.$nextTick();

    const mvuTabBtn = wrapper.findAll('.sv-scripts-tabs button').find((b) => b.text().includes('MVU'));
    if (!mvuTabBtn) throw new Error('缺 MVU 页签按钮');
    await mvuTabBtn.trigger('click');
    await flushPromises();

    expect(wrapper.findComponent(ScriptsMvuTab).exists()).toBe(true);
    expect(wrapper.text()).toContain('好感度');
    expect(wrapper.text()).toContain('雨宫悠奈');
    expect(wrapper.text()).toContain('68');
    expect(wrapper.text()).toContain('刚聊得很开心');
  });

  it('切到「酒馆脚本」页签显示脚本树空态且挂载时拉取脚本树', async () => {
    const { wrapper } = await mountModal();
    expect(vi.mocked(api.getScriptTree)).toHaveBeenCalled();

    const jsTabBtn = wrapper.findAll('.sv-scripts-tabs button').find((b) => b.text().includes('酒馆脚本'));
    if (!jsTabBtn) throw new Error('缺酒馆脚本页签按钮');
    await jsTabBtn.trigger('click');
    await flushPromises();

    expect(wrapper.text()).toContain('暂无脚本');
    expect(wrapper.text()).not.toContain('正则脚本（思维链/面板）');
  });

  it('正则页签默认将已激活正则排在停用正则之前，避免停用旧规则淹没首屏', async () => {
    vi.mocked(api.getActivePresetRegexScripts).mockResolvedValue([]);
    vi.mocked(api.getRegexScripts).mockResolvedValue([
      {
        id: 'g-off',
        script_name: '停用旧规则',
        find_regex: 'foo',
        replace_string: '',
        markdown_only: true,
        enabled: false,
      },
      {
        id: 'g-on',
        script_name: '已启用全局规则',
        find_regex: 'bar',
        replace_string: '',
        markdown_only: true,
        enabled: true,
      },
    ]);
    const { wrapper } = await mountModal();
    const names = wrapper.findAll('.rx-name').map((n) => n.text());
    expect(names).toEqual(['已启用全局规则', '停用旧规则']);
  });

  it('点击关闭置 scriptsOpen=false', async () => {
    const { store, wrapper } = await mountModal();
    store.scriptsOpen = true;
    await wrapper.vm.$nextTick();

    const closeBtn = wrapper.findAll('.sv-modal-head button').find((b) => b.text().includes('✕'));
    if (!closeBtn) throw new Error('缺关闭按钮');
    await closeBtn.trigger('click');
    expect(store.scriptsOpen).toBe(false);
  });
});
