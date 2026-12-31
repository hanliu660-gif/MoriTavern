// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import {
  clearQuickBarRuntimeActions,
  registerQuickBarAction,
  reloadQuickBarConfig,
  useQuickBar,
} from '../utils/quickBar';
import { shallowRef } from 'vue';
import { scriptPanelsOf } from './reader/useReaderScriptPanels';
import { activeComposer, mountReaderForTest } from './reader/readerHarness.test-helpers';
import { activeScriptPanel, resetGlobalTavernScriptsForTest, useGlobalTavernScripts } from '../composables/useGlobalTavernScripts';
import { clearCardScriptButtons, setStaticCardScriptButtons } from '../utils/cardScriptButtons';
import { motionMode, setMotionMode } from '../theme';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import type { StPresetDocument } from '../api/types';
import QuickBarManagerModal from './QuickBarManagerModal.vue';

const preset = shallowRef<StPresetDocument | null>(null);
vi.mock('../composables/useActiveScriptPreset', () => ({ useActiveScriptPreset: () => preset }));
vi.mock('../utils/sandboxBroadcast', async original => ({
  ...await original<typeof import('../utils/sandboxBroadcast')>(), broadcastCardEvent: vi.fn(),
}));

vi.mock('../api/quickReplies', () => ({
  createQuickReply: vi.fn().mockImplementation(async (input: Record<string, unknown>) => ({
    id: 99,
    ...input,
  })),
}));

vi.mock('../api', async (original) => ({
  ...await original<typeof import('../api')>(),
  listQuickReplies: vi.fn().mockResolvedValue([]),
  getCharacter: vi.fn().mockResolvedValue({ id: 'c', data_raw: {}, script_authorization_generation: '' }),
  getRegexScripts: vi.fn().mockResolvedValue([]),
  getScriptAuthorization: vi.fn().mockResolvedValue({ current_hash: '', authorized: false, script_authorization_generation: '' }),
  revokeScriptAuthorization: vi.fn().mockResolvedValue(undefined),
}));

enableAutoUnmount(afterEach);

beforeEach(() => {
  localStorage.clear();
  preset.value = null;
  resetGlobalTavernScriptsForTest();
  useGlobalTavernScripts().globalScriptsLoaded.value = true;
  clearCardScriptButtons();
  setActivePinia(createPinia());
  clearQuickBarRuntimeActions();
  reloadQuickBarConfig(localStorage);
});

afterEach(() => {
  clearCardScriptButtons();
  resetGlobalTavernScriptsForTest();
  clearQuickBarRuntimeActions();
  vi.restoreAllMocks();
});

describe('自定义快捷栏（Quick Bar）注册表、SDK 与界面', () => {
  it('默认关闭，支持开关/排序/显隐/增删持久化以及 插件运行期注册', () => {
    const qb = useQuickBar();
    expect(qb.config.value.enabled).toBe(false);
    expect(qb.config.value.displayMode).toBe('collapsible');
    expect(qb.config.value.items.length).toBeGreaterThanOrEqual(5);

    qb.setEnabled(true);
    qb.setDisplayMode('always');
    const firstId = qb.config.value.items[0].id;
    const secondId = qb.config.value.items[1].id;
    qb.moveItem(secondId, -1);
    expect(qb.config.value.items[0].id).toBe(secondId);
    expect(qb.config.value.items[1].id).toBe(firstId);

    qb.toggleItemVisible(firstId);
    expect(qb.visibleItems.value.some((x) => x.id === firstId)).toBe(false);

    // 重新从 localStorage 读回确认持久化生效
    reloadQuickBarConfig(localStorage);
    expect(qb.config.value.enabled).toBe(true);
    expect(qb.config.value.displayMode).toBe('always');
    expect(qb.config.value.items[0].id).toBe(secondId);

    const spy = vi.fn();
    const dispose = registerQuickBarAction({ id: 'demo', label: '测试扩展', onClick: spy });
    expect(qb.runtimeActions.value).toHaveLength(1);
    dispose();
    expect(qb.runtimeActions.value).toHaveLength(0);
  });

  it('QuickBar 支持常驻横滑与折叠弹出，并正确派发内置/指令/插件 动作', async () => {
    const store = useAppStore();
    const openMemorySpy = vi.spyOn(store, 'openMemory').mockImplementation(() => {});
    const qb = useQuickBar();
    qb.setEnabled(true);
    qb.setDisplayMode('collapsible');
    qb.addItem({
      id: 'custom:continue',
      kind: 'prompt',
      label: '继续剧情',
      icon: '⚡',
      payload: '请顺着当前节奏继续描写',
      autoSend: true,
      visible: true,
    });
    const sdkClick = vi.fn();
    registerQuickBarAction({ id: 'radar', label: '额度雷达', icon: '📡', onClick: sdkClick });


    store.currentCharacterId = 'c';
    store.currentSessionId = 's';
    const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
    const { wrapper } = await mountReaderForTest();
    const find = (label: string) => wrapper.findAll('.quick button').find(b => b.text().includes(label))!;
    const expand = async () => find('展开快捷栏').trigger('click');
    await expand();
    await find('记忆与压缩').trigger('click');
    expect(openMemorySpy).toHaveBeenCalledOnce();
    expect(find('记忆与压缩')).toBeUndefined();
    await expand();
    await find('继续剧情').trigger('click');
    await flushPromises();
    expect(send.mock.calls[0]?.[0]).toBe('请顺着当前节奏继续描写');
    expect(find('继续剧情')).toBeUndefined();
    await expand();
    await find('额度雷达').trigger('click');
    expect(sdkClick).toHaveBeenCalledOnce();
    expect(find('额度雷达')).toBeUndefined();
    await expand();
    await find('常驻显示').trigger('click');
    expect(qb.config.value.displayMode).toBe('always');
    await find('记忆与压缩').trigger('click');
    expect(openMemorySpy).toHaveBeenCalledTimes(2);
    await find('折叠快捷栏').trigger('click');
    expect(qb.config.value.displayMode).toBe('collapsible');
    expect(find('展开快捷栏')).toBeTruthy();
  });

  it('QuickBarManagerModal 可切换总开关、形态、添加快速回复与自定义指令', async () => {
    const qb = useQuickBar();
    const wrapper = mount(QuickBarManagerModal, { props: { open: true } });
    await flushPromises();

    // 启用总开关 & 切到常驻单行横滑
    await wrapper.get('.sv-qbm-head-ops button.sv-btn').trigger('click');
    expect(qb.config.value.enabled).toBe(true);
    await wrapper.findAll('.sv-qbm-seg-btn')[1].trigger('click');
    expect(qb.config.value.displayMode).toBe('always');

    await wrapper.get('.sv-qbm-section-head button').trigger('click');

    // 切到「快捷回复」直接新建快速回复并同步加入快捷栏
    await wrapper.findAll('.sv-qbm-tabs button')[1].trigger('click');
    await wrapper.get('[aria-label="快速回复名称"]').setValue('继续推进');
    await wrapper.get('[aria-label="快速回复内容"]').setValue('请接着刚才的情节往下写');
    await wrapper.get('.sv-qbm-qr-create .sv-qbm-form-foot button').trigger('click');
    await flushPromises();
    expect(qb.config.value.items.some((x) => x.id === 'qr:99' && x.label === '继续推进')).toBe(true);

    // 切到「自定义指令」并新增一条 /img 按钮
    await wrapper.findAll('.sv-qbm-tabs button')[2].trigger('click');
    await wrapper.get('[aria-label="按钮名称"]').setValue('画当前场景');
    await wrapper.get('[aria-label="指令内容"]').setValue('/img 画当前场景');
    await wrapper.get('.sv-qbm-form-foot button').trigger('click');
    expect(qb.config.value.items.some((x) => x.label === '画当前场景' && x.payload === '/img 画当前场景')).toBe(true);
  });
});

describe('脚本面板收纳', () => {
  function entries() {
    preset.value = { name: '预设', prompts: [], sampling: {}, prompt_order: [], raw_extra: { extensions: { tavern_helper: { scripts: [
      { type: 'script', id: 'one', name: '预设甲', content: '/* A */', button: { buttons: [{ name: '甲' }] } },
      { type: 'script', id: 'two', name: '预设乙', content: '/* B */', button: { buttons: [{ name: '乙' }] } },
    ] } } } };
    useGlobalTavernScripts().globalScriptTree.value = [{
      id: 'three', type: 'script', enabled: true, name: '全局面板', content: '/* C */',
      button: { enabled: true, buttons: [{ name: '操作' }] },
    }];
  }
  it.each(['always', 'collapsible'] as const)('在 %s 模式优先呈现面板和注册项，保留自定义顺序', async mode => {
    entries();
    useAppStore().currentCharacterId = 'c';
    const qb = useQuickBar();
    qb.setEnabled(true);
    qb.setDisplayMode(mode);
    qb.setIncludeCardScripts(true);
    registerQuickBarAction({ id: 'extra', label: '动态入口', onClick: vi.fn() });
    const prior = qb.visibleItems.value.map(i => i.id);
    const { wrapper: bar } = await mountReaderForTest();
    if (mode === 'collapsible') await bar.get('.quick .expandQuick').trigger('click');
    const pills = bar.findAll('.quick .quickBtn:not(.expandQuick)');
    expect(pills.slice(0, 4).map(b => b.text())).toEqual(['预设甲', '预设乙', '全局面板', '动态入口']);
    expect(bar.find('.kd-script-buttons').exists()).toBe(false);
    await pills[1].trigger('click');
    expect(activeScriptPanel.value).toMatchObject({ scope: 'preset', id: 'two' });
    expect(bar.find('.quick .is-card').exists()).toBe(mode !== 'collapsible');
    expect(qb.visibleItems.value.map(i => i.id)).toEqual(prior);
    activeScriptPanel.value = null;
    await flushPromises();
    expect(bar.find('[data-entry="interactive"]').exists()).toBe(false);
    expect(bar.find('#stream .column').exists()).toBe(true);
    qb.setIncludeCardScripts(false);
    await flushPromises();
    expect(bar.findAll('.kd-script-btn')).toHaveLength(3);
    expect(bar.find('.quick .is-card').exists()).toBe(false);
    qb.setEnabled(false);
    qb.setIncludeCardScripts(true);
    await flushPromises();
    expect(bar.findAll('.kd-script-btn')).toHaveLength(3);
  });
});

it('只合并相同来源的明确按钮，不误吞另一脚本同名操作或重复面板', async () => {
  const { scriptShortcuts } = await import('../composables/scriptShortcuts');
  const panel = { id: 'one', scope: 'preset' as const, name: '管理', content: '', buttons: [{ name: '设置' }] };
  const result = scriptShortcuts([panel, panel], [
    { name: '设置', scriptId: 'one', visible: true },
    { name: '设置', scriptId: 'two', visible: true },
  ]);
  expect(result).toHaveLength(2);
  expect(result[0].panel).toMatchObject({ id: 'one', initialButton: '设置' });
  expect(result[1].button?.scriptId).toBe('two');
});

it('同编号跨来源保留，缺少编号时只按唯一的脚本名和按钮名合并', async () => {
  const { scriptShortcuts } = await import('../composables/scriptShortcuts');
  const base = { id: 'same', name: '甲', scope: 'preset' as const, content: '', buttons: [{ name: '入口' }] };
  const second = { ...base, name: '乙', scope: 'global' as const };
  const result = scriptShortcuts([base, second], [{ name: '入口', visible: true, scriptName: '甲' }]);
  expect(result.map(r => r.panel?.scope)).toEqual(['preset', 'global']);
  expect(result[0].panel?.initialButton).toBe('入口');
  expect(result[1].panel?.initialButton).toBeUndefined();
});

it('同一脚本编号切换预设后图标随之切换，刷新和独立入口一致', async () => {
  useAppStore().currentCharacterId = 'c';
  const image = 'data:image/png;base64,AQID';
  const presets = [
    { raw_extra: { avatar: image, extensions: { tavern_helper: { scripts: [
      { type: 'script', id: 'one', name: '甲', content: '/* 甲 */' },
    ] } } } },
    { raw_extra: { extensions: { tavern_helper: { scripts: [
      { type: 'script', id: 'one', name: '乙', content: 'const AVATAR_URL = "https://example.invalid/b.png";' },
    ] } } } },
  ];
  const choose = (i: number) => {
    const doc = JSON.parse(JSON.stringify(presets[i]));
    doc.raw_extra.extensions.tavern_helper.scripts[0].button = { buttons: [{ name: '操作', visible: true }] };
    preset.value = doc;
  };
  const qb = useQuickBar();
  qb.setEnabled(true);
  choose(0);
  const { wrapper: bar } = await mountReaderForTest();
  await bar.get('.quick .expandQuick').trigger('click');
  expect(bar.get('.is-card img').attributes('src')).toBe(image);
  choose(1);
  await flushPromises();
  expect(bar.get('.is-card img').attributes('src')).toBe('https://example.invalid/b.png');
  qb.setDisplayMode('always');
  choose(0);
  await flushPromises();
  expect(bar.get('.is-card img').attributes('src')).toBe(image);
  qb.setIncludeCardScripts(false);
  choose(1);
  await flushPromises();
  expect(bar.get('.kd-script-btn img').attributes('src')).toBe('https://example.invalid/b.png');
});

it('首次出现脚本时默认合并，离开后复原，用户主动关闭后不能擅自再开', async () => {
  const { syncDefaultScriptBar } = await import('../utils/quickBar');
  const qb = useQuickBar();
  syncDefaultScriptBar(true);
  expect(qb.config.value).toMatchObject({ enabled: true, displayMode: 'always' });
  syncDefaultScriptBar(false);
  expect(qb.config.value.enabled).toBe(false);
  syncDefaultScriptBar(true);
  qb.setEnabled(false);
  syncDefaultScriptBar(true);
  expect(qb.config.value.enabled).toBe(false);
});

it('安全模式或未授权过滤卡入口，两个同名来源不猜按钮归属，重复注册只呈现一次', async () => {
  const { availableShortcuts } = await import('../composables/scriptShortcuts');
  const base = { id: 'same', scope: 'preset' as const, name: '管理', content: '', buttons: [{ name: '设置' }] };
  const panels = [base, { ...base, scope: 'character' as const }];
  const button = { name: '设置', visible: true, scriptName: '管理' };
  expect(availableShortcuts(panels, [button], true, true)).toEqual([]);
  expect(availableShortcuts(panels, [button], false, false).map(s => s.panel?.scope)).toEqual(['preset']);
  const visible = availableShortcuts(panels, [button, { ...button }], true, false);
  expect(visible).toHaveLength(3);
  expect(visible.every(s => !s.panel?.initialButton)).toBe(true);
});

it('内嵌图标、表情和静态头像可识别，拒绝脚本链接、网页正文和任意外链', async () => {
  const { scriptPanelIcon, declaredScriptIcon } = await import('../utils/scriptPanelIcon');
  expect(scriptPanelIcon({ icon: '🐾' })).toBe('🐾');
  expect(scriptPanelIcon({ avatar: 'javascript:alert(1)' })).toBeUndefined();
  expect(declaredScriptIcon('fetch("https://example.invalid/api")')).toBeUndefined();
  expect(declaredScriptIcon('const profileAvatarUrl = "https://example.invalid/face.webp"')).toBe('https://example.invalid/face.webp');
});

it('无本机偏好时插画主题展示常驻栏，切回经典复原，手动关闭优先', async () => {
  const { syncDefaultScriptBar } = await import('../utils/quickBar');
  const qb = useQuickBar();
  syncDefaultScriptBar(false, true);
  expect(qb.config.value).toMatchObject({ enabled: true, displayMode: 'always' });
  syncDefaultScriptBar(false, false);
  expect(qb.config.value.enabled).toBe(false);
  syncDefaultScriptBar(false, true);
  qb.setEnabled(false);
  syncDefaultScriptBar(true, true);
  expect(qb.config.value.enabled).toBe(false);
});

it('同名卡按来源去重，授权后可触发对应脚本，撤销后立即消失', async () => {
  const store = useAppStore();
  store.currentCharacterId = 'c';
  const qb = useQuickBar();
  qb.setEnabled(true);
  qb.setDisplayMode('always');
  setStaticCardScriptButtons(['one', 'one', 'two'].map(scriptId => ({
    scriptId, scriptName: scriptId, name: '同名按钮', visible: true,
  })));
  const { wrapper } = await mountReaderForTest();
  expect(wrapper.findAll('.quick .is-card')).toHaveLength(0);
  await store.authorizeCurrentCharacterScripts();
  await flushPromises();
  const buttons = wrapper.findAll('.quick .is-card');
  expect(buttons).toHaveLength(2);
  await buttons[1].trigger('click');
  expect(broadcastCardEvent).toHaveBeenCalledWith('script_button_two_同名按钮', { name: '同名按钮', scriptId: 'two' });
  store.revokeCharacterScripts('c');
  await flushPromises();
  expect(wrapper.findAll('.quick .is-card')).toHaveLength(0);
});

it('阅读主题管理排版和动效，快捷栏管理器的设置作用于当前阅读页', async () => {
  const { wrapper, store } = await mountReaderForTest();
  const qb = useQuickBar();
  const before = motionMode.value;
  await wrapper.findAll('[aria-label="切换主题"]')[0].trigger('click');
  const press = async (label: string) => {
    const button = wrapper.findAll('.page-theme button').find(b => b.text() === label);
    if (!button) throw new Error('主题按钮缺失 ' + label);
    await button.trigger('click');
  };
  try {
    expect(wrapper.findAll('.page-theme .themeChoice')).toHaveLength(4);
    await press('气泡');
    expect(store.chatLayoutStyle).toBe('bubble');
    expect(wrapper.get('#stream').classes()).toContain('bubbleReader');
    await press('书卷');
    expect(store.chatLayoutStyle).toBe('theater');
    expect(wrapper.get('.page-theme').text()).not.toContain('快捷栏');
    const manager = mount(QuickBarManagerModal, { props: { open: true } });
    try {
      const toggle = manager.get('.sv-qbm-head-ops button.sv-btn');
      if (!qb.config.value.enabled) await toggle.trigger('click');
      const [fold, always] = manager.findAll('.sv-qbm-seg-btn');
      await always.trigger('click');
      expect(qb.config.value).toMatchObject({ enabled: true, displayMode: 'always' });
      expect(wrapper.find('.expandQuick').exists()).toBe(false);
      await fold.trigger('click');
      expect(qb.config.value).toMatchObject({ enabled: true, displayMode: 'collapsible' });
      expect(wrapper.find('.expandQuick').exists()).toBe(true);
      await toggle.trigger('click');
      expect(qb.config.value.enabled).toBe(false);
      expect(wrapper.find('.expandQuick').exists()).toBe(false);
    } finally { manager.unmount(); }
    await press('减弱界面动效');
    expect(motionMode.value === 'reduced').toBe(before !== 'reduced');
  } finally { setMotionMode(before); }
});

it('折叠快捷栏可按返回收起，既有扩展按钮转向扩展管理', async () => {
  const store = useAppStore();
  const link = vi.spyOn(store, 'openSettingsAt').mockImplementation(() => {});
  const qb = useQuickBar();
  qb.setEnabled(true);
  qb.setDisplayMode('collapsible');
  qb.addItem({ kind: 'builtin', id: 'old-assets', builtinAction: 'assets', label: '管理扩展', visible: true });
  const { wrapper } = await mountReaderForTest();
  const toggle = wrapper.get('.quick .expandQuick');
  await toggle.trigger('click');
  await toggle.trigger('keydown', { key: 'Escape' });
  expect(toggle.attributes('aria-expanded')).toBe('false');
  expect(wrapper.find('.drawer').exists()).toBe(false);
  await toggle.trigger('click');
  const action = wrapper.findAll('.quick button').find(b => b.text().includes('管理扩展'));
  if (!action) throw new Error('扩展按钮缺失');
  await action.trigger('click');
  expect(link).toHaveBeenCalledWith('extensions');
});

it('快捷栏和画布共用面板筛选，纯脚本与已关闭入口不显示，来源不混用', () => {
  const common = { id: 's', name: '测试面板', content: '/* 仅提供按钮 */', enabled: true };
  const buttons = [{ name: '设置', visible: true }];
  const entries = [
    common, { ...common, buttons, enabled: false }, { ...common, content: ' ', buttons },
    { ...common, buttons: [{ name: '隐藏', visible: false }] }, { ...common, buttons },
  ];
  expect(scriptPanelsOf(entries, 'character')).toEqual([{ ...common, scope: 'character', buttons }]);
  expect(scriptPanelsOf(entries, 'preset', true)).toEqual([{ ...common, scope: 'preset', buttons, fromShortcut: true }]);
});

it('旧输入区不能再独立打开或自动启用第二套快捷栏', async () => {
  const qb = useQuickBar();
  qb.setEnabled(false);
  const { wrapper } = await mountReaderForTest();
  const input = await activeComposer(wrapper);
  expect(input.onQuickBarPrompt).toBeTypeOf('function');
  for (const name of ['onDesktopQuickBarClick', 'mobileDrawerOpen', 'showCollapsibleQuickBarTrigger', 'quickBarExpanded',
    'toggleQuickBarPanel', 'onOpenQuickBarManagerFromDrawer', 'quickBarDesktopTitle']) {
    expect(input).not.toHaveProperty(name);
  }
  expect(qb.config.value.enabled).toBe(false);
  await wrapper.get('.quick .addQuick').trigger('click');
  expect(qb.config.value.enabled).toBe(false);
});
