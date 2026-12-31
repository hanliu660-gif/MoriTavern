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

const mvuModule = vi.hoisted(() => ({ loaded: false }));
vi.mock('./ScriptsMvuTab.vue', async (original) => {
  mvuModule.loaded = true;
  return original<typeof import('./ScriptsMvuTab.vue')>();
});

import * as api from '../api';
import * as files from '../exportFile';
import { ref } from 'vue';
import { cancelActiveDialog, registerFeedbackHost, submitActiveDialog, useFeedbackState } from '../composables/useFeedback';
import { useAppStore } from '../store';
import ScriptsModal from './ScriptsModal.vue';
import ScriptsRegexTab from './ScriptsRegexTab.vue';
const eagerMvu = mvuModule.loaded;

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

  it('仅看同名规则时区分来源和匹配式，重复标识不会连带启停另一项', async () => {
    const base = { id: 'same', script_name: '晨雾', find_regex: '蓝', replace_string: '青', markdown_only: true, enabled: true };
    let global = [base, { ...base, find_regex: '红' }, { ...base, id: 'other', script_name: '孤立规则' }];
    vi.mocked(api.getRegexScripts).mockResolvedValueOnce(global);
    vi.mocked(api.getActivePresetRegexScripts).mockResolvedValueOnce([{ ...base, find_regex: '黄' }]);
    vi.mocked(api.saveRegexScripts).mockImplementation(async rows => {
      global = rows as typeof global;
      return { scripts: global, count: global.length, skipped: 0 };
    });
    const { wrapper: w } = await mountModal();
    try {
      await flushPromises();
      await w.get('[data-duplicate-rules]').trigger('click');
      expect(w.findAll('.rx-row')).toHaveLength(3);
      const list = w.get('.rx-list');
      expect(list.text()).toContain('预设');
      expect(list.text()).toContain('全局');
      expect(list.text()).toContain('蓝');
      expect(list.text()).toContain('黄');
      expect(list.text()).not.toContain('孤立规则');
      await list.get('.rx-switch').trigger('click');
      await flushPromises();
      expect(global.map(s => s.enabled)).toEqual([false, true, true]);
      await list.get('.rx-switch[aria-pressed="false"]').trigger('click');
      await flushPromises();
      expect(global.map(s => s.enabled)).toEqual([true, true, true]);
    } finally {
      w.unmount();
    }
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

  it('默认正则页不引入 MVU，切换时取消离开保留正则草稿，确认后载入变量页', async () => {
    expect(eagerMvu).toBe(false);
    vi.mocked(api.getRegexScripts).mockResolvedValue([]);
    const { wrapper } = await mountModal();
    const unregister = registerFeedbackHost();
    try {
      const add = wrapper.findAll('button').find((button) => button.text().includes('新建正则'))!;
      await add.trigger('click');
      await flushPromises();
      const field = '.rx-detail input[type=text]';
      await wrapper.get(field).setValue('保留草稿');
      const mvu = wrapper.get('.sv-scripts-tabs button:nth-child(2)');
      await mvu.trigger('click');
      expect(useFeedbackState().activeDialog.value?.title).toContain('未保存');
      cancelActiveDialog();
      await flushPromises();
      expect(wrapper.get<HTMLInputElement>(field).element.value).toBe('保留草稿');
      await mvu.trigger('click');
      submitActiveDialog();
      await vi.waitFor(() => expect(wrapper.findComponent({ name: 'ScriptsMvuTab' }).exists()).toBe(true));
      expect(mvuModule.loaded).toBe(true);
      await wrapper.get('.sv-scripts-tabs button:first-child').trigger('click');
      expect(wrapper.findComponent(ScriptsRegexTab).exists()).toBe(true);
      expect(api.saveRegexScripts).not.toHaveBeenCalled();
    } finally {
      unregister();
      wrapper.unmount();
    }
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
    await vi.waitFor(() => expect(wrapper.findComponent({ name: 'ScriptsMvuTab' }).exists()).toBe(true));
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

  it('新建正则先在窗口编辑，填写匹配式并保存后才提交', async () => {
    vi.mocked(api.getRegexScripts).mockResolvedValue([]);
    const { wrapper } = await mountModal();
    const add = wrapper.findAll('button').find(b => b.text().includes('新建正则'));
    if (!add) throw new Error('缺新建正则按钮');
    await add.trigger('click');
    await flushPromises();
    expect(api.saveRegexScripts).not.toHaveBeenCalled();
    const inputs = wrapper.findAll('.rx-detail input[type=text]');
    await inputs[1].setValue('示例');
    const save = wrapper.findAll('button').find(b => b.text() === '保存正则');
    if (!save) throw new Error('缺保存正则按钮');
    await save.trigger('click');
    await flushPromises();
    expect(api.saveRegexScripts).toHaveBeenCalledWith([expect.objectContaining({ find_regex: '示例', enabled: false })]);
    wrapper.unmount();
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

  it('阅读窗口的上一级和关闭共用未保存确认，取消后脚本草稿仍可编辑', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.scriptsOpen = true;
    const unregister = registerFeedbackHost();
    const wrapper = mount(ScriptsModal, { global: { provide: { readerMode: ref(true) } } });
    try {
      await flushPromises();
      await wrapper.get('.sv-scripts-tabs button:last-child').trigger('click');
      const add = wrapper.findAll('button').find(b => b.text().includes('新增脚本'));
      if (!add) throw new Error('缺新增脚本按钮');
      await add.trigger('click');
      await wrapper.get('.sv-scripts-editor input[type=text]').setValue('测试草稿');
      await wrapper.get('.sv-modal-head [aria-label="上一级"]').trigger('click');
      expect(useFeedbackState().activeDialog.value?.title).toContain('未保存');
      cancelActiveDialog();
      await flushPromises();
      expect(store.scriptsOpen).toBe(true);
      expect((wrapper.get('.sv-scripts-editor input[type=text]').element as HTMLInputElement).value).toBe('测试草稿');
      await wrapper.get('.sv-modal-head [aria-label="关闭"]').trigger('click');
      submitActiveDialog();
      await flushPromises();
      expect(store.scriptsOpen).toBe(false);
    } finally {
      unregister();
      wrapper.unmount();
    }
  });
});

it('只导出按钮与数据时以点击那一刻为准，读取期间取消勾选也不能写出脚本内容', async () => {
  const {wrapper}=await mountModal();
  const save=vi.spyOn(files,'saveExportFile').mockResolvedValue({saved:false, fileName:'',locationLabel:'',via:'browser'});
  try {
    const tab=wrapper.findAll('.sv-scripts-tabs button').find(b=>b.text().includes('酒馆脚本'));
    if(!tab)throw Error('酒馆脚本入口缺失');
    await tab.trigger('click');
    const choice=wrapper.findAll('label').find(el=>el.text().includes('仅 data/button'));
    if(!choice)throw Error('导出范围缺失');
    const check=choice.get('input');
    await check.setValue(true);
    let resolve!: (tree: api.ScriptTree)=>void;
    vi.mocked(api.getScriptTree).mockReturnValueOnce(new Promise(done=>{resolve=done;}));
    await wrapper.get('button[title*="脚本树保存"]').trigger('click');
    await check.setValue(false);
    resolve([{type:'script', id:'a', name:'蓝天', enabled:true, content:'示例正文', info:'说明', data:{n:1}}]);
    await vi.waitFor(()=>expect(save).toHaveBeenCalledTimes(1));
    const [name,text]=save.mock.calls[0];
    expect(name).toContain('仅data-button');
    const [node]=JSON.parse(String(text));
    expect(node).toMatchObject({name:'蓝天',data:{n:1}});
    expect(node).not.toHaveProperty('content');
    expect(node).not.toHaveProperty('info');
  } finally {
    save.mockRestore();
    wrapper.unmount();
  }
});
