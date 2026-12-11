// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import StPresetPanel from './StPresetPanel.vue';
import * as api from '../../api';

describe('StPresetPanel', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.restoreAllMocks();
  });

  it('renders preset library, pinned anchor badge, depth badge, and messages preview', async () => {
    vi.spyOn(api, 'listPresets').mockResolvedValue({
      ok: true,
      active_id: 'p-1',
      presets: [
        { id: 'p-1', name: '测试预设', updated_at: 1, prompt_count: 2, has_sampling: true, is_active: true },
      ],
    });
    vi.spyOn(api, 'previewPresetMessages').mockResolvedValue({
      ok: true,
      preset_name: '测试预设',
      count: 1,
      messages: [
        { index: 0, role: 'system', source_id: 'main', source_name: 'Main', kind: 'relative', content: '主词正文' },
      ],
    });

    const draft: api.PromptInjectConfig = {
      mode: 'st_preset',
      simple: {
        word_count_enabled: false,
        word_count: 200,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: '第三人称',
      },
      floors: [],
      active_preset_id: 'p-1',
      st_preset: {
        name: '测试预设',
        prompts: [
          {
            identifier: 'main',
            name: 'Main Prompt',
            role: 'system',
            content: '主词正文',
            system_prompt: true,
            marker: false,
            enabled: true,
            injection_position: 0,
            injection_depth: null,
            injection_order: 100,
            forbid_overrides: false,
          },
          {
            identifier: 'abs1',
            name: '深度提醒',
            role: 'system',
            content: '保持节奏',
            system_prompt: false,
            marker: false,
            enabled: true,
            injection_position: 1,
            injection_depth: 2,
            injection_order: 50,
            forbid_overrides: false,
          },
        ],
        prompt_order: [
          { identifier: 'main', enabled: true },
          { identifier: 'abs1', enabled: true },
        ],
        sampling: { temperature: 0.8 },
      },
    };

    const wrapper = mount(StPresetPanel, { props: { draft } });
    await flushPromises();

    expect(wrapper.text()).toContain('测试预设');
    expect(wrapper.text()).toContain('锚点');
    expect(wrapper.text()).toContain('@D2');
    // 移动端双层分组结构：条目名称与徽章独立成主行，角色选择与操作按钮独立成控制行，防止窄屏挤成单字
    expect(wrapper.find('.st-prompt-row .st-prompt-main .st-item-name').text()).toBe('Main Prompt');
    expect(wrapper.find('.st-prompt-row .st-prompt-ctrl .floor-select').exists()).toBe(true);

    const previewBtn = wrapper.findAll('button').find((b) => b.text().includes('预览完整消息'));
    expect(previewBtn).toBeTruthy();
    if (!previewBtn) throw new Error('missing preview button');
    await previewBtn.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('完整 messages[] 预览');
    expect(wrapper.text()).toContain('主词正文');
  });

  it('paginates huge presets to 40 rows by default and supports search/expand', async () => {
    const prompts: api.StPromptItem[] = Array.from({ length: 120 }, (_, i) => ({
      identifier: `p-${i}`,
      name: `条目 ${i}`,
      role: 'system',
      content: `内容 ${i}`,
      system_prompt: false,
      marker: false,
      enabled: i % 2 === 0,
      injection_position: 0,
      injection_depth: null,
      injection_order: 100,
      forbid_overrides: false,
    }));
    vi.spyOn(api, 'listPresets').mockResolvedValue({
      ok: true,
      active_id: 'big',
      presets: [{ id: 'big', name: '巨型预设', updated_at: 1, prompt_count: 120, has_sampling: false, is_active: true }],
    });
    const draft: api.PromptInjectConfig = {
      mode: 'st_preset',
      simple: {
        word_count_enabled: false,
        word_count: 200,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: '第三人称',
      },
      floors: [],
      active_preset_id: 'big',
      st_preset: {
        name: '巨型预设',
        prompts,
        prompt_order: prompts.map((p) => ({ identifier: p.identifier, enabled: p.enabled })),
        sampling: {},
      },
    };
    const wrapper = mount(StPresetPanel, { props: { draft } });
    await flushPromises();
    expect(wrapper.findAll('.floor-row')).toHaveLength(40);
    expect(wrapper.text()).toContain('显示 40 / 120');

    const expandBtn = wrapper.findAll('button').find((b) => b.text().includes('展开更多'));
    expect(expandBtn).toBeTruthy();
    if (!expandBtn) throw new Error('missing expand button');
    await expandBtn.trigger('click');
    expect(wrapper.findAll('.floor-row')).toHaveLength(80);
  });

  it('imports preset with attached regex scripts by default and refreshes global regex store', async () => {
    vi.spyOn(api, 'listPresets').mockResolvedValue({
      ok: true,
      active_id: null,
      presets: [],
    });
    const importSpy = vi.spyOn(api, 'importPresetFile').mockResolvedValue({
      ok: true,
      preset: {
        id: 'p-cat',
        name: '小猫之神',
        updated_at: 2,
        document: { name: '小猫之神', prompts: [], prompt_order: [], sampling: {} },
      },
      active_id: 'p-cat',
      presets: [{ id: 'p-cat', name: '小猫之神', updated_at: 2, prompt_count: 56, has_sampling: true, is_active: true }],
      imported_regex: 8,
      config: null,
    });
    const getRegexSpy = vi.spyOn(api, 'getRegexScripts').mockResolvedValue([]);

    const draft: api.PromptInjectConfig = {
      mode: 'st_preset',
      simple: {
        word_count_enabled: false,
        word_count: 200,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: '第三人称',
      },
      floors: [],
      active_preset_id: null,
      st_preset: null,
    };

    const wrapper = mount(StPresetPanel, { props: { draft } });
    await flushPromises();

    // 默认不额外复制到全局正则库（预设专属正则已自动随切换启停），手动勾选时才传 importRegex: 'append'
    const regexToggle = wrapper.find('.st-regex-toggle input[type="checkbox"]');
    expect((regexToggle.element as HTMLInputElement).checked).toBe(false);
    await regexToggle.setValue(true);

    const fileInput = wrapper.find('input[type="file"]');
    const file = new File(['{}'], 'meowssiah.json', { type: 'application/json' });
    Object.defineProperty(fileInput.element, 'files', { value: [file], configurable: true });
    await fileInput.trigger('change');
    await flushPromises();

    expect(importSpy).toHaveBeenCalledWith(file, { activate: true, importRegex: 'append' });
    expect(getRegexSpy).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain('同步导入 8 条预设正则');
  });

  it('includes built-in 默认预设 in library, renames import button to 导入预设, and previews built-in layers', async () => {
    vi.spyOn(api, 'listPresets').mockResolvedValue({
      ok: true,
      active_id: null,
      presets: [],
    });
    const previewSpy = vi.spyOn(api, 'getPromptPreview').mockResolvedValue({
      ok: true,
      mode: 'roleplay',
      note: '',
      layers: [
        { source: 'runtime_prompt', role: 'system', layer: 5, order: 0, content: '内置角色扮演默认提示词' },
      ],
      warnings: [],
    });

    const draft: api.PromptInjectConfig = {
      mode: 'st_preset',
      simple: {
        word_count_enabled: false,
        word_count: 200,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: '第三人称',
      },
      floors: [],
      active_preset_id: null,
      st_preset: null,
    };

    const wrapper = mount(StPresetPanel, { props: { draft } });
    await flushPromises();

    expect(wrapper.text()).toContain('默认预设');
    expect(wrapper.text()).not.toContain('未激活');
    expect(wrapper.text()).not.toContain('导入 ST 预设');
    expect(wrapper.findAll('button').some((b) => b.text().trim() === '导入预设')).toBe(true);

    const deleteBtn = wrapper.findAll('button').find((b) => b.text().trim() === '删除预设');
    expect(deleteBtn?.attributes('disabled')).toBeDefined();

    const previewBtn = wrapper.findAll('button').find((b) => b.text().includes('预览完整消息'));
    expect(previewBtn).toBeTruthy();
    await previewBtn!.trigger('click');
    await flushPromises();

    expect(previewSpy).toHaveBeenCalledWith(undefined, undefined, 'roleplay');
    expect(wrapper.text()).toContain('内置角色扮演默认提示词');
  });

  it('switches from an imported preset back to built-in 默认预设 and clears st_preset cleanly', async () => {
    vi.spyOn(api, 'listPresets').mockResolvedValue({
      ok: true,
      active_id: 'p-fox',
      presets: [
        { id: 'p-fox', name: '狐神抚', updated_at: 2, prompt_count: 220, has_sampling: true, is_active: true },
      ],
    });
    const saveSpy = vi.spyOn(api, 'savePromptInject').mockImplementation(async (cfg) => cfg);
    const activeRegexSpy = vi.spyOn(api, 'getActivePresetRegexScripts').mockResolvedValue([]);

    const draft: api.PromptInjectConfig = {
      mode: 'st_preset',
      simple: {
        word_count_enabled: false,
        word_count: 200,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: '第三人称',
      },
      floors: [],
      active_preset_id: 'p-fox',
      st_preset: {
        name: '狐神抚',
        prompts: [],
        prompt_order: [],
        sampling: {},
      },
    };

    const wrapper = mount(StPresetPanel, { props: { draft } });
    await flushPromises();

    const select = wrapper.find('select[aria-label="预设库"]');
    const options = select.findAll('option');
    expect(options[0].text()).toContain('默认预设');
    expect(options[1].text()).toContain('狐神抚');

    await select.setValue('__builtin_default__');
    const activateBtn = wrapper.findAll('button').find((b) => b.text().trim() === '切换激活');
    expect(activateBtn?.attributes('disabled')).toBeUndefined();
    await activateBtn!.trigger('click');
    await flushPromises();

    expect(saveSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        mode: 'st_preset',
        active_preset_id: null,
        st_preset: null,
      }),
    );
    expect(activeRegexSpy).toHaveBeenCalledTimes(1);
    expect(wrapper.emitted('synced')?.[0]?.[0]).toEqual(
      expect.objectContaining({
        mode: 'st_preset',
        active_preset_id: null,
        st_preset: null,
      }),
    );
    expect(wrapper.text()).toContain('已切换为「默认预设」');
  });
});
