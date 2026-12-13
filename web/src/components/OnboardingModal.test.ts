// @vitest-environment happy-dom
// 新手教程组件交互测试(v4 双模式统一精简版):
// 覆盖状态机:首屏点选模式直入对应唯一教程(角色扮演 5 步 / 任务工作台 4 步)→ 步骤推进
// →「带我去设置」最小化无遮罩浮条 → 浮条返回 → 完成/跳过写标记与面板回收。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import OnboardingModal from './OnboardingModal.vue';
import * as api from '../api';
import { restartApp } from '../platform';
import type { DataLocationStatus } from '../api';
import {
  DEFAULT_APP_MODE_KEY,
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
  task_records_dir: 'D:\\Kedai-Data\\task-records',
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

const RP_PLAN = buildTutorialPlan({ preference: 'roleplay', isAndroid: false });
const TASK_PLAN = buildTutorialPlan({ preference: 'task', isAndroid: false });
const titleAt = (plan: TutorialStepId[], n: number): string => STEP_COPY[plan[n - 1]].title;

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  vi.mocked(api.getDataLocation).mockReset();
  vi.mocked(api.selectDataLocation).mockReset();
  vi.mocked(restartApp).mockClear();
  vi.mocked(api.getDataLocation).mockResolvedValue(dataStatus);
});

describe('首启教程 · 双模式首屏与数据位置', () => {
  it('首屏渲染双模式卡片、跳过按钮与「记住上次模式」说明', () => {
    const { wrapper } = mountTour();
    expect(wrapper.text()).toContain('偏好选择');
    expect(wrapper.text()).toContain('1. 角色扮演');
    expect(wrapper.text()).toContain('2. 任务');
    expect(wrapper.text()).toContain('跳过教程，直接进入');
    expect(wrapper.text()).toContain('默认记住你上次使用的模式');
  });

  it('点选角色扮演即切入角色扮演模式、不锁死默认启动模式并直入第 1 / 5 步', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '1. 角色扮演');
    expect(store.appMode).toBe('roleplay');
    expect(localStorage.getItem(DEFAULT_APP_MODE_KEY)).toBeNull();
    expect(wrapper.text()).toContain(`第 1 / ${RP_PLAN.length} 步`);
    expect(wrapper.text()).toContain(titleAt(RP_PLAN, 1));
  });

  it('点选任务工作台即直入任务教程（4 步），无冗余范围选择屏', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '2. 任务');
    expect(store.appMode).toBe('task');
    expect(wrapper.text()).toContain(`第 1 / ${TASK_PLAN.length} 步`);
    expect(wrapper.text()).toContain(titleAt(TASK_PLAN, 1));
    expect(wrapper.findAll('button').some((b) => b.text().includes('带我去设置'))).toBe(false);
  });

  it('未选择数据位置:选模式后先选盘符 → 写指针并请求重启', async () => {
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
    await clickText(wrapper, '2. 任务');
    expect(wrapper.text()).toContain('数据保存位置');
    expect(wrapper.text()).toContain('D:\\MoriTavern-Data');
    await clickText(wrapper, '使用该位置');
    expect(api.selectDataLocation).toHaveBeenCalledWith('D');
    expect(restartApp).toHaveBeenCalledTimes(1);
  });

  it('首屏点「跳过教程，直接进入」立即关闭并写已完成标记', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '跳过教程，直接进入');
    expect(store.onboardingOpen).toBe(false);
    expect(shouldShowOnboarding(localStorage)).toBe(false);
    expect(JSON.parse(localStorage.getItem(ONBOARDING_KEY) ?? '{}').tutorials).toEqual([]);
  });
});

describe('首启教程 · 步骤推进与完成', () => {
  it('角色扮演 5 步完整推进，首步可点「重选模式」返回，结束屏可一键切看任务教程', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '1. 角色扮演');
    expect(wrapper.findAll('button').some((b) => b.text().includes('重选模式'))).toBe(true);
    await clickText(wrapper, '重选模式');
    expect(wrapper.text()).toContain('偏好选择');

    await clickText(wrapper, '1. 角色扮演');
    for (let i = 0; i < RP_PLAN.length; i++) {
      expect(wrapper.text()).toContain(titleAt(RP_PLAN, i + 1));
      await clickText(wrapper, i === RP_PLAN.length - 1 ? '完成教程' : '下一步');
    }
    expect(wrapper.text()).toContain('教程已结束');
    expect(wrapper.text()).not.toContain('执行器等级（Android）');

    // 结束屏可直接切换看另一模式教程
    await clickText(wrapper, '顺便看任务工作台教程');
    expect(store.appMode).toBe('task');
    expect(wrapper.text()).toContain(`第 1 / ${TASK_PLAN.length} 步`);
    expect(wrapper.text()).toContain(titleAt(TASK_PLAN, 1));
  });
});

describe('首启教程 · 带我去设置(浮条形态)', () => {
  async function gotoApiStep(wrapper: VueWrapper): Promise<void> {
    await clickText(wrapper, '1. 角色扮演');
    const apiIdx = RP_PLAN.findIndex((id) => id === 's-api');
    for (let i = 0; i < apiIdx; i++) await clickText(wrapper, '下一步');
  }

  it('点「带我去设置」:打开并定位设置、教程变浮条、浮条形态不渲染遮罩', async () => {
    const { wrapper, store } = mountTour();
    await gotoApiStep(wrapper);
    const n = RP_PLAN.findIndex((id) => id === 's-api') + 1;
    await clickText(wrapper, '带我去设置');

    expect(store.settingsOpen).toBe(true);
    expect(store.settingsNav?.request).toEqual({ kind: 'section', section: 'connections' });
    expect(wrapper.find('.ob-bar').exists()).toBe(true);
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(false);
    expect(wrapper.text()).toContain(
      `角色扮演教程 · 第 ${n} / ${RP_PLAN.length} 步 · ${STEP_COPY['s-api'].navLabel}`,
    );
  });

  it('浮条「继续教程」回到展开态且进度不变', async () => {
    const { wrapper } = mountTour();
    await gotoApiStep(wrapper);
    const n = RP_PLAN.findIndex((id) => id === 's-api') + 1;
    await clickText(wrapper, '带我去设置');
    await clickText(wrapper, '继续教程');
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(true);
    expect(wrapper.find('.ob-bar').exists()).toBe(false);
    expect(wrapper.text()).toContain(`第 ${n} / ${RP_PLAN.length} 步`);
  });

  it('结束时关掉由教程打开的独立面板;没被教程打开过的不碰', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '1. 角色扮演');
    const memIdx = RP_PLAN.findIndex((id) => id === 'r-memory');
    for (let i = 0; i < memIdx; i++) await clickText(wrapper, '下一步');
    expect(store.settingsNav).toBeNull();
    await clickText(wrapper, '带我去设置');
    expect(store.settingsNav?.request).toEqual({ kind: 'panel', panel: 'memory' });
    store.memoryOpen = true;
    store.importBundleOpen = true; // 用户自己开着的面板:教程不该碰它
    await clickText(wrapper, '✕');
    expect(store.memoryOpen).toBe(false);
    expect(store.importBundleOpen).toBe(true);
    expect(store.onboardingOpen).toBe(false);
    expect(JSON.parse(localStorage.getItem(ONBOARDING_KEY) ?? '{}').tutorials).toEqual(['roleplay']);
  });
});

describe('首启教程 · 跳过与重开记忆', () => {
  it('进入步骤后点 ✕ 关闭:记录已看模式且不锁死默认启动模式', async () => {
    const { wrapper, store } = mountTour();
    await clickText(wrapper, '1. 角色扮演');
    await clickText(wrapper, '✕');
    expect(store.appMode).toBe('roleplay');
    expect(localStorage.getItem(DEFAULT_APP_MODE_KEY)).toBeNull();
    expect(shouldShowOnboarding(localStorage)).toBe(false);
    expect(store.onboardingOpen).toBe(false);
    expect(store.settingsOpen).toBe(false);
  });

  it('已设过偏好时首屏预选该模式卡片(关于页重开场景)', () => {
    localStorage.setItem(DEFAULT_APP_MODE_KEY, 'task');
    const { wrapper } = mountTour();
    const taskOpt = wrapper.findAll('button').find((b) => b.text().includes('2. 任务'));
    expect(taskOpt?.classes()).toContain('on');
  });
});
