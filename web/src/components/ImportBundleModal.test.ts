// @vitest-environment jsdom
// 综合导入 / 导出弹窗测试(IMPHUB 步骤 C):嗅探预览、模式过滤说明、逐段执行与失败隔离、
// 回执形状、导出选段与下载。段载荷的完整形状矩阵在 utils/importBundle.test.ts,
// 本文件只管组件行为(勾选状态、API 调用与回执渲染)。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';

const sniffer = vi.hoisted(() => ({ loaded: false }));
vi.mock('../utils/stFileSniffer', async (importOriginal) => {
  sniffer.loaded = true;
  return importOriginal<typeof import('../utils/stFileSniffer')>();
});

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

const mocked = vi.hoisted(() => ({
  importPresetFile: vi.fn(),
  savePromptInject: vi.fn(),
  getPromptInject: vi.fn(),
  saveSettings: vi.fn(),
  getRegexScripts: vi.fn(),
  getActivePresetRegexScripts: vi.fn(),
  uploadWorldBook: vi.fn(),
  saveRegexScripts: vi.fn(),
  exportBundle: vi.fn(),
  detectLocalStInstalls: vi.fn().mockResolvedValue([]),
  listPresets: vi.fn().mockResolvedValue({ ok: true, active_id: null, presets: [] }),
  listAllSessions: vi.fn().mockResolvedValue([]),
  listCharacters: vi.fn().mockResolvedValue([]),
  listWorldBooks: vi.fn().mockResolvedValue([]),
}));
vi.mock('../api', async (importOriginal) => ({
  ...await importOriginal<typeof import('../api')>(),
  ...mocked,
}));
vi.mock('../exportFile', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../exportFile')>();
  return {
    ...orig,
    saveExportFile: vi.fn(async (name: string) => ({
      saved: true,
      fileName: name,
      path: `C:\\exports\\${name}`,
      locationLabel: `C:\\exports\\${name}`,
      via: 'dialog' as const,
    })),
  };
});
vi.mock('../composables/useFeedback', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../composables/useFeedback')>();
  return {
    ...orig,
    askConfirm: vi.fn().mockResolvedValue(true),
  };
});

import { saveExportFile } from '../exportFile';
import { askConfirm } from '../composables/useFeedback';
import { useAppStore } from '../store';
import ImportBundleModal from './ImportBundleModal.vue';

function bundleOf(sections: Record<string, unknown>): Record<string, unknown> {
  return {
    kedai_import_bundle: 1,
    exported_at: '2026-10-09T00:00:00Z',
    generator: { app: 'kedai', version: '0.4.1' },
    app_mode: 'roleplay',
    sections,
  };
}

/** 触发文件选择(真实 change 事件;源码只读 target.files 并写回 value) */
function pickFile(payload: unknown, name = 'bundle.json'): Event {
  const text = typeof payload === 'string' ? payload : JSON.stringify(payload);
  const file = new File([text], name, { type: 'application/json' });
  const evt = new Event('change');
  Object.defineProperty(evt, 'target', { value: { files: [file], value: '' } });
  return evt;
}

async function mountModal() {
  setActivePinia(createPinia());
  const store = useAppStore();
  const wrapper = mount(ImportBundleModal);
  return { store, wrapper };
}

/** 给组件内隐藏 input 投递文件并等待解析完成(change 事件的 target 需自定义,故直接派发) */
async function feed(wrapper: ReturnType<typeof mount>, payload: unknown, name?: string): Promise<void> {
  const importTab = wrapper.findAll('button').find((b) => b.text().trim() === '文件导入');
  if (importTab) await importTab.trigger('click');
  const input = wrapper.find('input[type="file"]');
  const evt = pickFile(payload, name);
  (input.element as HTMLInputElement).dispatchEvent(evt);
  await flushPromises();
  await vi.waitFor(() => expect(wrapper.text()).not.toContain('正在识别…'));
  await flushPromises();
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(window, 'confirm').mockReturnValue(true);
  vi.mocked(askConfirm).mockResolvedValue(true);
  mocked.importPresetFile.mockResolvedValue({
    ok: true,
    preset: { id: 'p-1', name: 'ST测试预设', updated_at: 1, document: { name: 'ST测试预设', prompts: [{}, {}], prompt_order: [], sampling: {} } },
    active_id: 'p-1',
    presets: [],
    imported_regex: 0,
    config: null,
  });
  mocked.savePromptInject.mockImplementation(async (cfg: unknown) => cfg);
  mocked.getPromptInject.mockResolvedValue({ mode: 'complex', simple: {}, floors: [] });
  mocked.saveSettings.mockResolvedValue({ ok: true, settings: { agent_system_prompt: '酒馆' } });
  mocked.getRegexScripts.mockResolvedValue([]);
  mocked.getActivePresetRegexScripts.mockResolvedValue([]);
  mocked.saveRegexScripts.mockResolvedValue({ count: 2, skipped: 0, scripts: [] });
});

describe('ImportBundleModal(综合导入)', () => {
  it.each([
    ['', '角色.png', '文件是空的'],
    ['<!doctype HTML><html><title>example</title>', '角色.json', '网页'],
    ['https://example.invalid/card', '角色.url', '链接'],
  ])('没有取得实际文件时提醒使用原件 %s', async (payload, name, reason) => {
    const { wrapper } = await mountModal();
    try {
      await feed(wrapper, payload, name);
      expect(wrapper.text()).toContain(reason);
      expect(wrapper.text()).not.toContain('导入预览');
      expect(wrapper.text()).not.toContain('example.invalid');
    } finally {
      wrapper.unmount();
    }
  });

  it('打开弹窗及拦截整库备份时不加载独立文件解析器，选择普通文件才加载', async () => {
    const { wrapper } = await mountModal();
    try {
      expect(sniffer.loaded).toBe(false);
      await feed(wrapper, {}, 'backup.mori');
      expect(wrapper.text()).toContain('从备份恢复');
      expect(wrapper.text()).toContain('当前可用的操作');
      expect(sniffer.loaded).toBe(false);
      await feed(wrapper, {}, 'card.json');
      expect(sniffer.loaded).toBe(true);
    } finally {
      wrapper.unmount();
    }
  });

  it('只预览可导入的酒馆设置，其他旧段进入跳过说明', async () => {
    const { wrapper } = await mountModal();
    await feed(
      wrapper,
      bundleOf({
        preset_entries: { format: 'kedai_inject', mode: 'complex', simple: {}, floors: [{ id: 'f', order: 0 }] },
        prompts: { system: '酒馆' },
        flows: { flows: [{ steps: [] }] },
      }),
    );
    const text = wrapper.text();
    expect(text).toContain('预设条目');
    expect(text).toContain('角色系统提示词');
    expect(text).toContain('未知段');
    expect(text).toContain('共 1 项');
    expect(wrapper.find('#impb-sel-preset_entries').exists()).toBe(false);
    expect(wrapper.get<HTMLInputElement>('#impb-sel-prompts').element.checked).toBe(false);
    expect(wrapper.find('[aria-label="楼层导入方式"]').exists()).toBe(false);
    expect(mocked.savePromptInject).not.toHaveBeenCalled();

  });

  it('逐段执行:调对应 API 并在回执逐条列出;替换类先二次确认', async () => {
    const { wrapper } = await mountModal();
    await feed(
      wrapper,
      bundleOf({
        preset_entries: { format: 'kedai_inject', mode: 'complex', simple: {}, floors: [] },
        prompts: { system: { roleplay: '酒馆', task: '旧内容' }, runtime: '运行提示词' },
        regex_scripts: [{ script_name: 'A', find_regex: 'x' }],
      }),
    );
    await wrapper.get('#impb-sel-prompts').setValue(true);
    await wrapper.get('#impb-sel-regex_scripts').setValue(true);
    const btn = wrapper.findAll('button').find((b) => b.text().includes('开始导入'));
    await btn?.trigger('click');
    await flushPromises();

    expect(askConfirm).toHaveBeenCalledTimes(1);
    expect(mocked.savePromptInject).not.toHaveBeenCalled();
    expect(mocked.saveSettings).toHaveBeenCalledWith({ agent_system_prompt: '酒馆' });
    expect(mocked.saveRegexScripts).toHaveBeenCalledTimes(1);
    const text = wrapper.text();
    expect(text).not.toContain('已替换注入配置');
    expect(text).toContain('已写入角色系统提示词');
    expect(text).toContain('已替换全局正则库');
    // 回执状态标签
    expect(wrapper.findAll('.impb-status.ok').length).toBe(2);
  });

  it('失败隔离:一段失败不阻断其余段(失败段标红、其余照常执行)', async () => {
    mocked.saveSettings.mockResolvedValueOnce({ ok: false });
    const { wrapper } = await mountModal();
    await feed(
      wrapper,
      bundleOf({
        prompts: { system: '酒馆' },
        regex_scripts: [{ script_name: 'A', find_regex: 'x' }],
      }),
    );
    await wrapper.get('#impb-sel-prompts').setValue(true);
    await wrapper.get('#impb-sel-regex_scripts').setValue(true);
    const btn = wrapper.findAll('button').find((b) => b.text().includes('开始导入'));
    await btn?.trigger('click');
    await flushPromises();

    expect(mocked.saveRegexScripts).toHaveBeenCalledTimes(1);
    const text = wrapper.text();
    expect(text).toContain('服务未确认设置已保存');
    expect(text).toContain('1 段成功，1 段失败');
    expect(wrapper.findAll('.impb-status.failed').length).toBe(1);
    expect(wrapper.findAll('.impb-status.ok').length).toBe(1);
  });

  it('取消替换确认 → 一段都不执行', async () => {
    vi.mocked(askConfirm).mockResolvedValueOnce(false);
    const { wrapper } = await mountModal();
    await feed(wrapper, bundleOf({ regex_scripts: [{ script_name: 'A', find_regex: 'x' }] }));
    const btn = wrapper.findAll('button').find((b) => b.text().includes('开始导入'));
    await btn?.trigger('click');
    await flushPromises();
    expect(mocked.saveRegexScripts).not.toHaveBeenCalled();
  });

  it('无法识别的文件 → 就地错误提示,不产生预览', async () => {
    const { wrapper } = await mountModal();
    await feed(wrapper, { foo: 1 });
    expect(wrapper.text()).toContain('解析失败');
    expect(wrapper.text()).toContain('无法识别');
  });

  it('世界书预览说明全局和单角色范围，完成后展示当前绑定与管理入口', async () => {
    const { wrapper, store } = await mountModal();
    store.characters = [{ id: 'c1', name: '青山', chara_name: '青山', file_path: '', avatar_path: null, description: '', created_at: '' }];
    mocked.uploadWorldBook.mockResolvedValueOnce({ id: 'w1', name: '小岛', enabled: true, character_id: 'c1' });
    await feed(wrapper, { name: '小岛', entries: { 0: { uid: 0, content: '岩岸', key: ['石头'] } } }, 'world.json');
    expect(wrapper.text()).toContain('所有角色');
    await wrapper.get('.impb-section select').setValue('c1');
    expect(wrapper.text()).toContain('仅对「青山」');
    await wrapper.get('.impb-section .primary').trigger('click');
    await flushPromises();
    expect(mocked.uploadWorldBook).toHaveBeenCalledWith(expect.any(File), 'c1');
    expect(wrapper.get('.sv-feedback').text()).toContain('已启用');
    expect(wrapper.get('.sv-feedback').text()).toContain('青山');
    expect(wrapper.text()).toContain('世界书');
    expect(wrapper.get('.impb-section select').attributes('disabled')).toBeDefined();
    wrapper.unmount();
  });

  it('混合配置包仅默认导入预设，不能连带改写系统提示词、旧配置或全局正则', async () => {
    const { wrapper } = await mountModal();
    const original = JSON.stringify({ prompts: [{ identifier: 'main', role: 'system', content: '  原文\n禁词 {{user}}  ' }] });
    await feed(wrapper, bundleOf({
      preset_entries: { format: 'st_preset', text: original },
      prompts: { system: '不要自动写入' },
      regex_scripts: [{ script_name: 'A', find_regex: 'x' }],
    }));
    expect(wrapper.get<HTMLInputElement>('#impb-sel-preset_entries').element.checked).toBe(true);
    for (const section of ['prompts', 'regex_scripts']) {
      expect(wrapper.get<HTMLInputElement>('#impb-sel-' + section).element.checked).toBe(false);
    }
    await wrapper.get('.sv-btn-fill').trigger('click');
    await flushPromises();
    expect(mocked.importPresetFile).toHaveBeenCalledWith(expect.any(File), { activate: false });
    expect(await mocked.importPresetFile.mock.calls[0][0].text()).toBe(original);
    expect(mocked.saveSettings).not.toHaveBeenCalled();
    expect(mocked.savePromptInject).not.toHaveBeenCalled();
    expect(mocked.saveRegexScripts).not.toHaveBeenCalled();
    expect(mocked.getActivePresetRegexScripts).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('预设内嵌正则不默认复制到全局库', async () => {
    const { wrapper } = await mountModal();
    const input = { prompts: [{ identifier: 'main', content: '原文' }],
      extensions: { regex_scripts: [{ scriptName: 'A', findRegex: 'x' }] } };
    await feed(wrapper, input, 'native.json');
    expect(wrapper.get<HTMLInputElement>('#impb-sel-regex_scripts').element.checked).toBe(false);
    await wrapper.get('.sv-btn-fill').trigger('click');
    await flushPromises();
    expect(JSON.parse(await mocked.importPresetFile.mock.calls[0][0].text())).toEqual(input);
    expect(mocked.saveRegexScripts).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('仅入库的预设不切换预设正则，且解释下一步如何启用', async () => {
    const { wrapper } = await mountModal();
    await feed(wrapper, { prompts: [{ identifier: 'main', name: '主提示', role: 'system', content: '初稿' }] }, 'light.json');
    expect(wrapper.get<HTMLInputElement>('.impb-section input:not([id])').element.checked).toBe(false);
    expect(wrapper.text()).toContain('仅加入预设库');
    await wrapper.get('.sv-btn-fill').trigger('click');
    await flushPromises();
    expect(mocked.importPresetFile).toHaveBeenCalledWith(expect.any(File), { activate: false });
    expect(mocked.getActivePresetRegexScripts).not.toHaveBeenCalled();
    expect(wrapper.text()).toContain('点选即可');
    wrapper.unmount();
  });

  it('预设导入成功后若正则刷新失败，仅重试刷新且不重复导入', async () => {
    const { wrapper, store } = await mountModal();
    store.currentCharacterId = 'c1';
    mocked.getActivePresetRegexScripts.mockRejectedValueOnce(new Error('断网'));
    await feed(wrapper, { prompts: [{ identifier: 'main', name: '主提示', role: 'system', content: '初稿' }] }, 'rain.json');
    await wrapper.get('.impb-section input:not([id])').setValue(true);
    await wrapper.get('.sv-btn-fill').trigger('click');
    await flushPromises();
    expect(mocked.getActivePresetRegexScripts.mock.calls[0]?.[0]).toBe('c1');
    expect(wrapper.text()).toContain('预设正则刷新失败');
    expect(wrapper.get('.sv-btn-fill').attributes('disabled')).toBeDefined();
    await wrapper.get('[data-retry-preset]').trigger('click');
    await flushPromises();
    expect(mocked.getActivePresetRegexScripts).toHaveBeenCalledTimes(2);
    expect(mocked.importPresetFile).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).not.toContain('预设正则刷新失败');
    wrapper.unmount();
  });

  it('酒馆预设 JSON 统一走原生多预设库 importPresetFile 而不是旧楼层接口', async () => {
    const { wrapper } = await mountModal();
    const stPreset = {
      prompts: [
        { identifier: 'main', name: 'Main', role: 'system', content: 'hi', system_prompt: true, enabled: true },
      ],
      prompt_order: [{ character_id: 100001, order: [{ identifier: 'main', enabled: true }] }],
    };
    await feed(wrapper, stPreset, 'meow.json');
    const btn = wrapper.findAll('button').find((b) => b.text().includes('开始导入'));
    await btn?.trigger('click');
    await flushPromises();

    expect(mocked.importPresetFile).toHaveBeenCalledTimes(1);
    expect(mocked.importPresetFile.mock.calls[0][1]).toEqual({ activate: false });
    expect(wrapper.text()).toContain('预设');
  });
});

describe('ImportBundleModal(综合导出)', () => {
  it('导出选段:客户端过滤 sections 并按段序重建,文件名按日期', async () => {
    mocked.exportBundle.mockResolvedValue({
      bundle: bundleOf({
        preset_entries: { format: 'kedai_inject', mode: 'complex', simple: {}, floors: [] },
        prompts: { system: { roleplay: '应保留', task: '已停用' }, runtime: '旧内容' },
        flows: { flows: [] },
      }),
      warnings: [],
    });
    const { wrapper } = await mountModal();
    // 切到导出页签
    const exportTab = wrapper.findAll('button').find((b) => b.text().includes('导出配置包'));
    await exportTab?.trigger('click');
    await wrapper.find('#impb-exp-preset_entries').setValue(false);
    const btn = wrapper.findAll('button').find((b) => b.text().includes('导出配置包（'));
    await btn?.trigger('click');
    await flushPromises();

    expect(mocked.exportBundle).toHaveBeenCalledWith();
    expect(saveExportFile).toHaveBeenCalledTimes(1);
    const [name, text] = vi.mocked(saveExportFile).mock.calls[0];
    expect(String(name)).toMatch(/^moritavern-bundle-\d{4}-\d{2}-\d{2}\.json$/);
    expect(JSON.parse(String(text)).sections).toEqual({ prompts: { system: '应保留' } });
    expect(String(text)).not.toMatch(/app_mode|已停用|旧内容/);
    expect(text).not.toContain('"preset_entries"');
    expect(wrapper.text()).toContain('C:\\exports\\');
  });

  it('导出仅列出预设、角色系统提示词和正则', async () => {
    const { wrapper } = await mountModal();
    const exportTab = wrapper.findAll('button').find((b) => b.text().includes('导出配置包'));
    await exportTab?.trigger('click');
    expect(wrapper.find('#impb-exp-preset_entries').exists()).toBe(true);
    expect(wrapper.find('#impb-exp-regex_scripts').exists()).toBe(true);
    expect(wrapper.find('#impb-exp-prompts').exists()).toBe(true);
    expect(wrapper.find('#impb-exp-flows').exists()).toBe(false);
  });
});

it('默认不探测本机目录或预载会话，保留酒馆导入入口', async () => {
  const { wrapper } = await mountModal();
  await flushPromises();
  expect(wrapper.get('.impb-tab.active').text()).toContain('文件导入');
  expect(wrapper.text()).not.toContain('Kedai');
  expect(mocked.detectLocalStInstalls).not.toHaveBeenCalled();
  expect(mocked.listAllSessions).not.toHaveBeenCalled();
  await feed(wrapper, {}, 'old.DB');
  expect(wrapper.text()).toContain('不支持');
  expect(wrapper.text()).toContain('角色卡');
  expect(wrapper.text()).toContain('整库迁入');
  expect(wrapper.text()).toContain('配置包');
});
