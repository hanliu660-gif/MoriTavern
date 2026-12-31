// @vitest-environment happy-dom
// →「连接主模型」最小化无遮罩浮条 → 浮条返回 → 完成/跳过写标记与面板回收。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import OnboardingModal from './OnboardingModal.vue';
import * as api from '../api';
import { restartApp } from '../platform';
import type { DataLocationStatus } from '../api';
import {
  ONBOARDING_KEY,
  shouldShowOnboarding,
  buildTutorialPlan,
  type TutorialStepId,
} from '../onboarding';
import { STEP_COPY } from '../utils/tutorialCopy';
import { useAppStore } from '../store';

vi.mock('../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../api')>();
  return {
    ...actual,
    getDataLocation: vi.fn(),
    selectDataLocation: vi.fn(),
  };
});
vi.mock('../platform', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../platform')>();
  return { ...actual, restartApp: vi.fn(async () => true) };
});

const dataStatus: DataLocationStatus = {
  managed: true,
  pending: false,
  root: 'D:\\Kedai-Data',
  data_dir: 'D:\\Kedai-Data\\data',
  images_dir: 'D:\\Kedai-Data\\outputs\\images',
  imports_dir: 'D:\\Kedai-Data\\imports',
  default_drive: 'D',
  drives: [{ letter: 'C' }, { letter: 'D' }],
  legacy_data: false,
  pointer: 'C:\\Users\\u\\AppData\\Roaming\\com.kedai.app\\data-location.json',
  error: null,
};

function mountTour(): { wrapper: VueWrapper; store: ReturnType<typeof useAppStore> } {
  const wrapper = mount(OnboardingModal);
  return { wrapper, store: useAppStore() };
}

async function clickText(wrapper: VueWrapper, text: string): Promise<void> {
  const btn = wrapper.findAll('button').find((b) => b.text().includes(text));
  expect(btn, `未找到按钮:${text}`).toBeTruthy();
  await btn?.trigger('click');
  await flushPromises();
}

const RP_PLAN = buildTutorialPlan();
const titleAt = (plan: TutorialStepId[], n: number): string => STEP_COPY[plan[n - 1]].title;

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  vi.mocked(api.getDataLocation).mockReset();
  vi.mocked(api.selectDataLocation).mockReset();
  vi.mocked(restartApp).mockClear();
  vi.mocked(api.getDataLocation).mockResolvedValue(dataStatus);
});

describe('酒馆教程与数据位置', () => {
  it('欢迎页仅展示酒馆引导与配色，忽略旧偏好', async () => {
    localStorage.setItem('kedai.default-app-mode.v2', 'task');
    const { wrapper } = mountTour();
    expect(wrapper.text()).toContain('开始教程');
    expect(wrapper.text()).toContain('直接进入酒馆');
    expect(wrapper.text()).not.toMatch(/任务|模式|执行器/);
    await clickText(wrapper, '开始教程');
    expect(wrapper.text()).toContain(titleAt(RP_PLAN, 1));
    expect(localStorage.getItem('kedai.default-app-mode.v2')).toBe('task');
  });

  it('Android 即使旧状态仍标记待迁移，也不让用户填写路径或选择盘符', async () => {
    vi.mocked(api.getDataLocation).mockResolvedValue({
      ...dataStatus, platform: 'android', pending: true, drives: [],
    });
    const { wrapper } = mountTour();
    await clickText(wrapper, '开始教程');
    expect(wrapper.text()).toContain(titleAt(RP_PLAN, 1));
    expect(api.selectDataLocation).not.toHaveBeenCalled();
  });

  it('Windows 首次选择盘符后请求重启', async () => {
    vi.mocked(api.getDataLocation).mockResolvedValue({
      ...dataStatus,
      pending: true,
      root: null,
    });
    vi.mocked(api.selectDataLocation).mockResolvedValue({
      root: 'D:\\Kedai-Data',
      migrated: false,
      restart_required: true,
    });
    const { wrapper } = mountTour();
    await flushPromises();
    await clickText(wrapper, '开始教程');
    expect(wrapper.text()).toContain('数据保存位置');
    expect(wrapper.text()).toContain('D:\\MoriTavern-Data');
    await clickText(wrapper, '使用该位置');
    expect(api.selectDataLocation).toHaveBeenCalledWith('D');
    expect(restartApp).toHaveBeenCalledTimes(1);
  });

  it('首屏点「直接进入酒馆」立即关闭并写已完成标记', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '直接进入酒馆');
    expect(store.onboardingOpen).toBe(false);
    expect(shouldShowOnboarding(localStorage)).toBe(false);
    expect(JSON.parse(localStorage.getItem(ONBOARDING_KEY) ?? '{}')).not.toHaveProperty('tutorials');
  });
});

describe('首启教程 · 步骤推进与完成', () => {
  it('两步即可进入酒馆，可返回欢迎页和直达扩展管理', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '开始教程');
    expect(wrapper.findAll('button').some((b) => b.text().includes('返回欢迎页'))).toBe(true);
    await clickText(wrapper, '返回欢迎页');
    expect(wrapper.text()).toContain('欢迎来到');

    await clickText(wrapper, '开始教程');
    for (let i = 0; i < RP_PLAN.length; i++) {
      expect(wrapper.text()).toContain(titleAt(RP_PLAN, i + 1));
      if (i < RP_PLAN.length - 1) await clickText(wrapper, '下一步');
    }
    expect(wrapper.text()).toContain('进入酒馆');
    expect(shouldShowOnboarding(localStorage)).toBe(true);
    expect(wrapper.text()).not.toContain('执行器等级（Android）');

    expect(wrapper.find('.ob-extras').exists()).toBe(false);
    await clickText(wrapper, '使用指南');
    await clickText(wrapper, '管理酒馆扩展');
    expect(store.settingsNav?.request).toEqual({ kind: 'section', section: 'extensions' });
    expect(store.onboardingOpen).toBe(false);
  });
});

describe('首启教程 · 连接主模型(浮条形态)', () => {
  async function gotoApiStep(wrapper: VueWrapper): Promise<void> {
    await clickText(wrapper, '开始教程');
    const apiIdx = RP_PLAN.findIndex((id) => id === 's-api');
    for (let i = 0; i < apiIdx; i++) await clickText(wrapper, '下一步');
  }

  it('欢迎页可直接打开连接，教程解释测试范围、保存和首条回复费用', async () => {
    const { wrapper, store } = mountTour();
    try {
      await clickText(wrapper, '已有模型或资料');
      await clickText(wrapper, '连接主模型');
      expect(store.settingsNav?.request).toEqual({ kind: 'section', section: 'connections' });
      expect(store.onboardingOpen).toBe(false);
      const text = STEP_COPY['s-api'].lines.join('');
      expect(text).toMatch(/新增连接[\s\S]*测试连接[\s\S]*模型列表[\s\S]*保存并应用[\s\S]*可能收费/);
    } finally {
      wrapper.unmount();
    }
  });

  it('缩小教程只挂到当前连接窗口，避开正在退场的窗口，返回后清空停靠位', async () => {
    const { wrapper } = mountTour();
    const area = document.createElement('div');
    area.innerHTML = `<div class="sv-modal-mask"><section class="readerSection" data-section="connections">
        <div data-tour-dock id="current-tour"></div></section></div>
      <div class="sv-modal-mask" inert><section class="readerSection" data-section="connections">
        <div data-tour-dock id="old-tour"></div></section></div>`;
    document.body.append(area);
    try {
      await gotoApiStep(wrapper);
      expect(wrapper.findAll('[aria-current="step"]')).toHaveLength(1);
      await clickText(wrapper, '连接主模型');
      await vi.waitFor(() => expect(area.querySelector('#current-tour .ob-bar')).toBeTruthy());
      expect(area.querySelector('#old-tour .ob-bar')).toBeNull();
      const target = area.querySelector<HTMLButtonElement>('#current-tour .ob-bar button');
      if (!target) throw new Error('未找到继续教程按钮');
      target.click();
      await flushPromises();
      expect(area.querySelector('.ob-bar')).toBeNull();
      expect(wrapper.text()).toContain(STEP_COPY['s-api'].title);
    } finally {
      area.remove();
      wrapper.unmount();
    }
  });

  it('导入正在处理文件时不能用教程强行关闭导入窗口', async () => {
    const { wrapper, store } = mountTour();
    const owner = document.createElement('div');
    owner.className = 'sv-modal-mask';
    owner.innerHTML = '<div class="sv-modal transfer"><div data-tour-dock data-tour-busy="true"></div></div>';
    document.body.append(owner);
    try {
      await clickText(wrapper, '开始教程');
      await clickText(wrapper, '迁入备份');
      store.importBundleOpen = true;
      await vi.waitFor(() => expect(owner.querySelector('.ob-bar button:disabled')).toBeTruthy());
      owner.querySelector<HTMLButtonElement>('[title="跳过教程"]')?.click();
      await flushPromises();
      expect(store.importBundleOpen).toBe(true);
      expect(store.onboardingOpen).toBe(false);
    } finally {
      owner.remove();
      wrapper.unmount();
    }
  });

  it('点「连接主模型」:打开并定位设置、教程变浮条、浮条形态不渲染遮罩', async () => {
    const { wrapper, store } = mountTour();
    await gotoApiStep(wrapper);
    const n = RP_PLAN.findIndex((id) => id === 's-api') + 1;
    await clickText(wrapper, '连接主模型');

    expect(store.settingsOpen).toBe(true);
    expect(store.settingsNav?.request).toEqual({ kind: 'section', section: 'connections' });
    expect(wrapper.find('.ob-bar').exists()).toBe(true);
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(false);
    expect(wrapper.text()).toContain(
      `第 ${n} / ${RP_PLAN.length} 步 · 模型与回复`,
    );
  });

  it('浮条「继续教程」回到展开态且进度不变', async () => {
    const { wrapper } = mountTour();
    await gotoApiStep(wrapper);
    const n = RP_PLAN.findIndex((id) => id === 's-api') + 1;
    await clickText(wrapper, '连接主模型');
    await clickText(wrapper, '继续教程');
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(true);
    expect(wrapper.find('.ob-bar').exists()).toBe(false);
    expect(wrapper.text()).toContain(`第 ${n} / ${RP_PLAN.length} 步`);
  });

  it('结束时关掉由教程打开的独立面板;没被教程打开过的不碰', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '开始教程');
    await clickText(wrapper, '下一步');
    await clickText(wrapper, '使用指南');
    await clickText(wrapper, '剧情记忆');
    expect(store.settingsNav).toBeNull();
    await clickText(wrapper, '打开记忆与压缩');
    expect(store.settingsNav?.request).toEqual({ kind: 'panel', panel: 'memory' });
    store.memoryOpen = true;
    store.importBundleOpen = true; // 用户自己开着的面板:教程不该碰它
    await wrapper.get('[aria-label="跳过教程"]').trigger('click');
    expect(store.memoryOpen).toBe(false);
    expect(store.importBundleOpen).toBe(true);
    expect(store.onboardingOpen).toBe(false);
    expect(JSON.parse(localStorage.getItem(ONBOARDING_KEY) ?? '{}')).toEqual({
      version: 1, done: true, completedAt: expect.any(String),
    });
  });
});

describe('酒馆入门实操', () => {
  it('四张封面可直接切换，进入教程后能随时返回', async () => {
    const { wrapper } = mountTour();
    expect(wrapper.findAll('.ob-pal-chip')).toHaveLength(4);
    expect(wrapper.find('.ob-pal-chip[aria-pressed="true"]').exists()).toBe(true);
    await wrapper.get('.ob-pal-chip[aria-pressed="false"]').trigger('click');
    expect(wrapper.findAll('.ob-pal-chip[aria-pressed="true"]')).toHaveLength(1);
    await clickText(wrapper, '开始教程');
    await clickText(wrapper, '下一步');
    await clickText(wrapper, '上一步');
    expect(wrapper.text()).toContain(STEP_COPY['r-card'].title);
    await clickText(wrapper, '返回欢迎页');
    expect(wrapper.findAll('.ob-pal-chip')).toHaveLength(4);
    wrapper.unmount();
  });

  it('取消导入无副作用，单卡走正式导入，失败可原地重试，处理中禁止重复提交', async () => {
    const { wrapper, store } = mountTour();
    const upload = vi.spyOn(store, 'uploadCharacter').mockRejectedValueOnce(new Error('failed'));
    await clickText(wrapper, '开始教程');
    await wrapper.get('input[type=file]').trigger('change');
    expect(upload).not.toHaveBeenCalled();
    const file = new File(['{}'], 'test.json');
    const input = wrapper.get('input[type=file]');
    Object.defineProperty(input.element, 'files', { configurable: true, value: [file] });
    await input.trigger('change');
    await flushPromises();
    expect(wrapper.get('[role=alert]').text()).toContain('重试');
    expect(store.importBundleOpen).toBe(false);
    let release!: () => void;
    upload.mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { release = resolve; });
      return { id: 'new' } as Awaited<ReturnType<typeof store.uploadCharacter>>;
    });
    await input.trigger('change');
    expect(wrapper.get('.ob-next').attributes('disabled')).toBeDefined();
    await input.trigger('change');
    expect(upload).toHaveBeenCalledTimes(2);
    release();
    await flushPromises();
    expect(wrapper.text()).toContain('已导入');
    expect(wrapper.text()).not.toContain('已选中');
    expect(shouldShowOnboarding(localStorage)).toBe(true);
    wrapper.unmount();
  });

  it('模型连接后可直接进入酒馆，不插入模拟聊天或代发消息', async () => {
    const { wrapper, store } = mountTour();
    store.onboardingOpen = true;
    await clickText(wrapper, '开始教程');
    expect(wrapper.findAll('.ob-steps button')).toHaveLength(2);
    await clickText(wrapper, '下一步');
    expect(wrapper.text()).toContain('第 2 / 2 步');
    expect(wrapper.text()).not.toMatch(/下一步|练习|第一句话|酒馆老板|剧情记忆/);
    expect(wrapper.find('.ob-practice').exists()).toBe(false);
    await clickText(wrapper, '进入酒馆');
    expect(store.messages).toHaveLength(0);
    expect(store.onboardingOpen).toBe(false);
    expect(shouldShowOnboarding(localStorage)).toBe(false);
    wrapper.unmount();
  });

  it('使用指南按需展开，查看后回到模型页，原进度不变', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '开始教程');
    await clickText(wrapper, '下一步');
    await clickText(wrapper, '使用指南');
    for (const [name, action] of [['预设与正则', '打开预设'], ['剧情记忆', '打开记忆与压缩'], ['多端同步', '打开多端同步']]) {
      await clickText(wrapper, name);
      expect(wrapper.text()).toContain(action);
      await clickText(wrapper, '返回指南');
      expect(wrapper.text()).toContain('第 2 / 2 步');
    }
    await clickText(wrapper, '进入酒馆');
    expect(store.onboardingOpen).toBe(false);
    expect(shouldShowOnboarding(localStorage)).toBe(false);
    wrapper.unmount();
  });
});
