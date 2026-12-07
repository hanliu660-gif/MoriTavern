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
import { buildMoriPublicApi } from '../sdk/moriApi';
import QuickBar from './QuickBar.vue';
import QuickBarManagerModal from './QuickBarManagerModal.vue';

vi.mock('../api/extensions', () => ({
  listExtensions: vi.fn().mockResolvedValue({
    ok: true,
    safe_mode: false,
    trusted_origins: [],
    extensions: [
      {
        id: 'wardrobe-widget',
        name: '衣柜挂件',
        version: '1.0.0',
        kind: 'widget',
        author: 'community',
        description: '快速换装小挂件',
        permissions: [],
        enabled: true,
        installed_at: '2026-12-07T00:00:00Z',
        source_type: 'zip',
      },
    ],
    starters: [],
  }),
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
}));

enableAutoUnmount(afterEach);

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  clearQuickBarRuntimeActions();
  reloadQuickBarConfig(localStorage);
});

afterEach(() => {
  clearQuickBarRuntimeActions();
  vi.restoreAllMocks();
});

describe('自定义快捷栏（Quick Bar）注册表、SDK 与界面', () => {
  it('默认关闭，支持开关/排序/显隐/增删持久化以及 SDK 运行期注册', () => {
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

    // SDK 门面暴露 quickBar 注册接口
    const sdk = buildMoriPublicApi();
    expect(sdk.capabilities.quickBar).toBe(true);
    const spy = vi.fn();
    const dispose = sdk.quickBar.register({ id: 'demo', label: '测试扩展', onClick: spy });
    expect(sdk.quickBar.list()).toHaveLength(1);
    dispose();
    expect(sdk.quickBar.list()).toHaveLength(0);
  });

  it('QuickBar 支持常驻横滑与折叠弹出，并正确派发内置/指令/挂件/SDK 动作', async () => {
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
    qb.addItem({
      id: 'widget:wardrobe-widget',
      kind: 'widget',
      widgetId: 'wardrobe-widget',
      label: '衣柜挂件',
      icon: '🧩',
      visible: true,
    });
    const sdkClick = vi.fn();
    registerQuickBarAction({ id: 'radar', label: '额度雷达', icon: '📡', onClick: sdkClick });

    const widgetSpy = vi.fn();
    window.addEventListener('kedai:open-widget', widgetSpy);

    const wrapper = mount(QuickBar, { props: { expanded: true } });
    await flushPromises();

    expect(wrapper.find('.sv-qbar-panel').exists()).toBe(true);
    const pills = wrapper.findAll('button.sv-qbar-pill');
    const findPill = (txt: string) => pills.find((b) => b.text().includes(txt))!;

    await findPill('记忆与压缩').trigger('click');
    expect(openMemorySpy).toHaveBeenCalledOnce();
    expect(wrapper.emitted('close')).toBeTruthy();

    await findPill('继续剧情').trigger('click');
    expect(wrapper.emitted('fill-prompt')?.[0]).toEqual(['请顺着当前节奏继续描写', true]);

    await findPill('衣柜挂件').trigger('click');
    expect(widgetSpy).toHaveBeenCalledOnce();
    expect((widgetSpy.mock.calls[0][0] as CustomEvent).detail).toBe('wardrobe-widget');

    await findPill('额度雷达').trigger('click');
    expect(sdkClick).toHaveBeenCalledOnce();

    window.removeEventListener('kedai:open-widget', widgetSpy);
  });

  it('QuickBarManagerModal 可切换总开关、形态、添加已装挂件与自定义指令', async () => {
    const qb = useQuickBar();
    const wrapper = mount(QuickBarManagerModal, { props: { open: true } });
    await flushPromises();

    // 启用总开关 & 切到常驻单行横滑
    await wrapper.get('.sv-qbm-head-ops button.sv-btn').trigger('click');
    expect(qb.config.value.enabled).toBe(true);
    await wrapper.findAll('.sv-qbm-seg-btn')[1].trigger('click');
    expect(qb.config.value.displayMode).toBe('always');

    // 打开添加面板，切到「扩展挂件」并添加「衣柜挂件」
    await wrapper.get('.sv-qbm-section-head button').trigger('click');
    await wrapper.findAll('.sv-qbm-tabs button')[1].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('衣柜挂件');
    await wrapper.get('.sv-qbm-cat-item').trigger('click');
    expect(qb.config.value.items.some((x) => x.widgetId === 'wardrobe-widget')).toBe(true);

    // 切到「快捷回复」直接新建快速回复并同步加入快捷栏
    await wrapper.findAll('.sv-qbm-tabs button')[2].trigger('click');
    await wrapper.get('[aria-label="快速回复名称"]').setValue('继续推进');
    await wrapper.get('[aria-label="快速回复内容"]').setValue('请接着刚才的情节往下写');
    await wrapper.get('.sv-qbm-qr-create .sv-qbm-form-foot button').trigger('click');
    await flushPromises();
    expect(qb.config.value.items.some((x) => x.id === 'qr:99' && x.label === '继续推进')).toBe(true);

    // 切到「自定义指令」并新增一条 /img 按钮
    await wrapper.findAll('.sv-qbm-tabs button')[3].trigger('click');
    await wrapper.get('[aria-label="按钮名称"]').setValue('画当前场景');
    await wrapper.get('[aria-label="指令内容"]').setValue('/img 画当前场景');
    await wrapper.get('.sv-qbm-form-foot button').trigger('click');
    expect(qb.config.value.items.some((x) => x.label === '画当前场景' && x.payload === '/img 画当前场景')).toBe(true);
  });
});
