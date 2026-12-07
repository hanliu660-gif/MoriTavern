// @vitest-environment happy-dom
// SettingsHub 组件测试(阶段 A 补测):332 行,设置中心两层导航,此前无测试。
// 覆盖:导航区渲染、一级域切换、二级项点击切分区、以及 task 模式下的分区过滤
// (角色扮演专属项被隐藏;「执行流程」必须可见——IFW-3 入口错位回归)。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { mount } from '@vue/test-utils';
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
  return { ...orig, listModels: vi.fn().mockResolvedValue([]), getSettings: vi.fn().mockResolvedValue({}) };
});
vi.mock('../api/health', () => ({
  health: vi.fn().mockResolvedValue({ ok: true, version: '0.0.0-test' }),
}));

// 屏蔽分区懒加载(本用例只验证「设置中心导航 + 任务模式下分区过滤」,与分区内部无关)。
//
// 必要性(2026-09-16 实测):SettingsModal 的 9 个分区经 lazyModal→defineAsyncComponent
// 动态 import,「点击域」会触发加载。测试随即结束、import 仍在飞行,环境拆除后该 Promise
// 才 reject → lazyModal 的 onError 重试一次 → 二次失败触发 console.error(报错文案与
// uiPrefs.modalLoadError 写入)→ 该 console 调用在 worker 关闭时呈 pending(vitest 报
// EnvironmentTeardownError: Closing rpc while "onUserConsoleLog" was pending)→ **退出码 1**,
// 而断言其实全绿。它只在全量套件下复现(单文件跑 10 次 0 失败;加入第 89 个测试文件后
// 触发率约 4/24),因为能否命中取决于 vitest 的 worker 调度——属测试生命周期缺陷而非产品缺陷。
// 屏蔽懒加载后本文件不再产生任何挂起的动态 import,判定确定。
vi.mock('../asyncModal', () => ({
  lazyModal: () => ({ name: 'StubSettingsSection', render: () => null }),
}));

import { useAppStore } from '../store';
import SettingsHub from './SettingsHub.vue';
import { formatBuildInfoText, resolveSectionKey } from './settings/settingsHubMeta';
import { useSettingsHubNav } from './settings/useSettingsHubNav';
import { INLINE_MODAL_COMPONENTS, INLINE_PANEL_FLAG } from './settings/inlinePanels';
import { STEP_COPY } from '../utils/tutorialCopy';
import type { SettingsNavRequest, TutorialPanelKey, TutorialStepId } from '../onboarding';

function mountHub() {
  setActivePinia(createPinia());
  return { store: useAppStore(), wrapper: mount(SettingsHub) };
}

describe('SettingsHub 组件(阶段 A 补测)', () => {
  beforeEach(() => {
    memStorage.clear();
  });

  it('所有内嵌面板 flag 在 inlinePanels 均有对应异步组件映射', () => {
    for (const flag of Object.values(INLINE_PANEL_FLAG)) {
      expect(INLINE_MODAL_COMPONENTS[flag]).toBeDefined();
    }
  });

  it('挂载渲染设置中心容器与左侧导航', () => {
    const { wrapper } = mountHub();
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(true);
    expect(wrapper.find('.sv-hub-nav').exists()).toBe(true);
    expect(wrapper.findAll('.sv-hub-nav-item').length).toBeGreaterThan(0);
  });

  it('一级域按钮带序号渲染(01/02…)', () => {
    const { wrapper } = mountHub();
    expect(wrapper.find('.sv-hub-nav-idx').text()).toBe('01');
  });

  it('点击一级域后该域呈 active 态', async () => {
    const { wrapper } = mountHub();
    const items = wrapper.findAll('.sv-hub-nav-item');
    expect(items.length).toBeGreaterThan(1);

    await items[1].trigger('click');
    expect(items[1].classes()).toContain('active');
  });

  it('点击二级 section 项切换右侧内容区(active 态转移)', async () => {
    const { wrapper } = mountHub();
    const subs = wrapper.findAll('.hub-sub-item');
    expect(subs.length).toBeGreaterThan(0);
    await subs[0].trigger('click');
    // section 项点击后应有一个二级项为 active
    const activeCount = wrapper.findAll('.hub-sub-item.active').length;
    expect(activeCount).toBe(1);
  });

  it('任务模式下「执行流程」入口可见(IFW-3 回归)', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'task';
    await nextTick();

    // 「对话与提示词」域在任务模式下整域隐藏,故一级域下标与角色扮演模式不同,按文案定位
    const agentDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('Agent 与任务'));
    expect(agentDomain).toBeTruthy();
    await agentDomain?.trigger('click');

    const labels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(labels).toContain('执行流程');
  });

  it('任务模式下纯角色域「酒馆与创作」整域隐藏，不再留空主菜单；「数据与记忆」域保留综合导入入口', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'task';
    await nextTick();

    const dialogDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('酒馆与创作'));
    expect(dialogDomain, '任务模式「酒馆与创作」可用项为 0，应整域隐藏').toBeFalsy();

    const dataDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('数据与记忆'));
    await dataDomain?.trigger('click');
    const dataLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(dataLabels.some((l) => l.includes('综合导入 / 导出'))).toBe(true);
    expect(dataLabels.some((l) => l.includes('记忆库与压缩'))).toBe(false);
  });

  it('「Agent 与任务」整域归属任务模式：角色扮演模式隐藏，任务模式下「授权与命令执行」等全项可见', async () => {
    const { store, wrapper } = mountHub();
    // 角色扮演模式：整域隐藏，只保留 5 个酒馆核心域
    store.appMode = 'roleplay';
    await nextTick();
    expect(wrapper.findAll('.sv-hub-nav-item').map((b) => b.text())).not.toContainEqual(
      expect.stringContaining('Agent 与任务'),
    );

    // 任务模式：「Agent 与任务」出现且「授权与命令执行」「执行流程」「编码能力包」全可见
    store.appMode = 'task';
    await nextTick();
    const agentDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('Agent 与任务'));
    expect(agentDomain, 'task 模式应有「Agent 与任务」域').toBeTruthy();
    await agentDomain?.trigger('click');

    const labels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(labels).toContain('授权与命令执行');
    expect(labels).toContain('执行流程');
    expect(labels).toContain('编码能力包');
  });
});

// 分区定位请求(新手教程「带我去设置」,2026-09-27):openSettingsAt 置 uiPrefs.settingsNav,
// 本组件 watch 它并把两级导航落到目标分区。断言按右栏标题(「功能域 · 分区」)判定——
// 那是用户实际看到的定位结果,而不是内部 ref 的镜像。
describe('SettingsHub 分区定位(新手教程「带我去设置」)', () => {
  beforeEach(() => {
    memStorage.clear();
  });

  it('openSettingsAt 落到目标分区并同时切到其所属功能域', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'task';
    await nextTick();
    store.openSettingsAt('exec');
    await nextTick();

    expect(store.settingsOpen).toBe(true);
    // 1 步跨域定位:授权与命令执行在「Agent 与任务」域下,而默认激活域是「连接与模型」
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 授权与命令执行');
    const activeNav = wrapper.findAll('.sv-hub-nav-item.active').map((b) => b.text());
    expect(activeNav[0]).toContain('Agent 与任务');
  });

  it('请求先于挂载(首次「带我去设置」的真实路径):挂载后即定位到目标分区,并消费掉请求', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.appMode = 'task';
    // 教程点击时设置弹窗尚未挂载(chunk 懒加载):请求先落到 store,mount 才发生
    store.openSettingsAt('exec');
    const wrapper = mount(SettingsHub);
    await nextTick();

    expect(wrapper.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 授权与命令执行');
    expect(store.settingsNav).toBeNull();
  });

  it('请求被消费后,用户自己再打开综合设置不会被上一次请求带着跳分区', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.appMode = 'task';
    store.openSettingsAt('exec');
    const first = mount(SettingsHub);
    await nextTick();
    expect(first.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 授权与命令执行');

    // 用户关掉设置后自己再点「综合设置」(没有新请求)→ 落回默认分区,不沿用上次定位
    store.settingsOpen = false;
    await nextTick();
    const second = mount(SettingsHub);
    await nextTick();
    expect(second.find('.sv-hub-content-title').text()).toBe('连接与模型 · 连接配置');
  });

  it('连续两次请求同一分区都生效(nonce 递增,不因值相同被跳过)', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'task';
    await nextTick();
    store.openSettingsAt('exec');
    await nextTick();
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 授权与命令执行');

    // 用户手动切走后再来一次同一分区:必须重新落回去
    const apiDomain = wrapper.findAll('.sv-hub-nav-item').find((b) => b.text().includes('连接与模型'));
    await apiDomain?.trigger('click');
    expect(wrapper.find('.sv-hub-content-title').text()).not.toBe('Agent 与任务 · 授权与命令执行');

    store.openSettingsAt('exec');
    await nextTick();
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 授权与命令执行');
  });

  it('目标分区在当前模式下不可见时保持原分区(不改动、不报错)', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'task';
    await nextTick();
    const before = wrapper.find('.sv-hub-content-title').text();

    // 「提示词注入」是角色扮演专属分区,任务模式下整域隐藏
    store.openSettingsAt('prompt');
    await nextTick();

    expect(wrapper.find('.sv-hub-content-title').text()).toBe(before);
  });
});

// TUTSYNC OB-9 + OB-12(2026-10-10):action 型落点与「教程每个落点必须落得下去」。
//
// 为什么这两组断言必须存在:设置二级项有两种形态——section(切内容区)与 action(打开独立面板)。
// 教程原先只支持 section,于是 IMPHUB 后的「综合导入 / 导出」「附件管理」根本没法带用户去;
// 而「教程引用的分区/面板改名或删掉」这件事此前**没有任何信号**(2026-10-10 实测:教程承诺的
// 「预设导入」早在 IMPHUB 步骤 C 被删,54 例测试全绿)。本组断言把「落点存在」变成机器约束。
describe('SettingsHub · action 型落点与教程落点穷尽校验', () => {
  beforeEach(() => {
    memStorage.clear();
  });

  it('openSettingsPanel 在综合设置内原地内嵌展示目标面板（不关 Hub、不二次弹窗）', async () => {
    const { store, wrapper } = mountHub();
    store.settingsOpen = true;
    store.openSettingsPanel('importBundle');
    await nextTick();

    expect(store.settingsOpen).toBe(true);
    expect(store.importBundleOpen).toBe(false);
    expect(wrapper.find('.sv-hub-inline-panel').exists()).toBe(true);
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('数据与记忆 · 综合导入 / 导出');
    expect(store.settingsNav).toBeNull();
  });

  it('全部 panel 键都能在综合设置右侧原地内嵌展开', async () => {
    const expectedTitle: Record<TutorialPanelKey, string> = {
      importBundle: '数据与记忆 · 综合导入 / 导出',
      assets: '外观与体验 · 扩展与插件',
      memory: '数据与记忆 · 记忆库与压缩',
      scripts: '酒馆与创作 · 正则与脚本',
      groupChat: '酒馆与创作 · 多角色群聊',
      phoneSim: '酒馆与创作 · 剧情小手机',
    };
    for (const panel of ['importBundle', 'assets', 'memory', 'scripts', 'groupChat', 'phoneSim'] as const) {
      setActivePinia(createPinia());
      const store = useAppStore();
      store.openSettingsPanel(panel);
      const wrapper = mount(SettingsHub);
      await nextTick();
      expect(wrapper.find('.sv-hub-inline-panel').exists(), `${panel} 应原地内嵌展示`).toBe(true);
      expect(wrapper.find('.sv-hub-content-title').text()).toBe(expectedTitle[panel]);
      wrapper.unmount();
    }
  });

  it('找不到同名 action 时不报错(请求仍被消费)', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.openSettingsPanel('assets');
    store.assetsOpen = false; // 模拟面板被用户随手关掉后,Hub 再次挂载不应重复弹面板
    const wrapper = mount(SettingsHub);
    await nextTick();
    expect(store.settingsNav).toBeNull();
    wrapper.unmount();
  });

  it('教程每个步骤的落点都存在:section 型标题逐字命中、panel 型面板打开', async () => {
    const navSteps = (Object.keys(STEP_COPY) as TutorialStepId[]).filter(
      (id) => STEP_COPY[id].nav,
    );
    // 2026-12 新手教程 v2 + 快速玩酒馆 5 步起飞：12 个带设置/面板跳转落点的核心步骤
    expect(navSteps.length).toBe(12);

    for (const id of navSteps) {
      setActivePinia(createPinia());
      const store = useAppStore();
      const nav = STEP_COPY[id].nav as SettingsNavRequest;
      const label = STEP_COPY[id].navLabel ?? '';
      // 任务专属教程步骤（Agent 与任务域）在任务模式下验证落点
      if (nav.kind === 'section' && ['agent', 'flow', 'mcp', 'exec', 'coding', 'literary', 'vision'].includes(nav.section)) {
        store.appMode = 'task';
      }
      if (nav.kind === 'section') store.openSettingsAt(nav.section);
      else store.openSettingsPanel(nav.panel);
      const wrapper = mount(SettingsHub);
      await nextTick();

      if (nav.kind === 'section') {
        // section 型:右栏标题 = 「功能域 · 分区」,应与教程写的 navLabel **逐字相同**
        expect(
          wrapper.find('.sv-hub-content-title').text(),
          `${id} 的 navLabel 与真实标题不符`,
        ).toBe(label);
      } else {
        // panel 型:在 Hub 右侧原地内嵌对应工具面板，标题包含项标签且不二次弹窗
        expect(
          wrapper.find('.sv-hub-inline-panel').exists(),
          `${id} 指向的内嵌面板不存在(action 项被删或改名?)`,
        ).toBe(true);
        expect(wrapper.find('.sv-hub-content-title').text()).toContain(label);
      }
      wrapper.unmount();
    }
  });

  /**
   * 设置分区合并(2026-11-07):`model`(模型与生成)并入 `api`(现名「API 与模型」)。
   *
   * 两条都要锁:(a) 新标签存在且旧标签消失;(b) 按**旧键**定位仍能落到内容上——
   * 教程历史落点、`uiPrefs.settingsNav` 残留目标、按旧键写死的深链接都属于后者。
   * 缺 (b) 会让用户「设置打开了但停在默认分区」,比不合并更难自查。
   */
  it('分区拆分:连接配置为首屏且与生成与预算去重拆分,旧 model 键仍重定向到生成与预算', async () => {
    const { store, wrapper } = mountHub();
    const labels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(labels.some((l) => l.includes('连接配置'))).toBe(true);
    expect(labels.some((l) => l.includes('生成与预算'))).toBe(true);
    expect(labels.some((l) => l.includes('模型与生成'))).toBe(false);

    // 旧键定位:必须落到「连接与模型 · 生成与预算」
    store.openSettingsAt('model');
    await nextTick();
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('连接与模型 · 生成与预算');
  });

  it('P1-2:角色模式整域隐藏「Agent 与任务」(只留 5 域)，任务模式整域隐藏「酒馆与创作」且展示完整 Agent 项', async () => {
    const { store, wrapper } = mountHub();
    // 角色扮演模式：整域隐藏「Agent 与任务」，仅保留 5 个酒馆域
    const rpDomains = wrapper.findAll('.sv-hub-nav-item').map((b) => b.text());
    expect(rpDomains).toHaveLength(5);
    expect(rpDomains.some((t) => t.includes('Agent 与任务'))).toBe(false);

    // 扩展与插件上提到「外观与体验」，角色/任务双模式一眼可见
    const appearanceDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('外观与体验'));
    await appearanceDomain?.trigger('click');
    const appearanceLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(appearanceLabels.some((l) => l.includes('扩展与插件'))).toBe(true);

    // 切到任务模式：「Agent 与任务」整域出现（含编码能力包、MCP 服务、执行流程），「酒馆与创作」整域消失
    store.appMode = 'task';
    await nextTick();
    const taskDomains = wrapper.findAll('.sv-hub-nav-item').map((b) => b.text());
    expect(taskDomains).toHaveLength(5);
    const agentDomainTask = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('Agent 与任务'));
    expect(agentDomainTask, '任务模式应展示「Agent 与任务」域').toBeTruthy();
    await agentDomainTask?.trigger('click');
    const agentLabelsTask = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(agentLabelsTask.some((l) => l.includes('编码能力包'))).toBe(true);
    expect(agentLabelsTask.some((l) => l.includes('MCP 服务'))).toBe(true);

    const dialogDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('酒馆与创作'));
    expect(dialogDomain, '任务模式「酒馆与创作」应整域消失').toBeFalsy();

    const aboutDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('高级与关于'));
    await aboutDomain?.trigger('click');
    const aboutLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    for (const hidden of ['宏调试', '事件监控', '优化面板', '仓库索引']) {
      expect(aboutLabels.some((l) => l.includes(hidden)), `任务模式不应显示 ${hidden}`).toBe(false);
    }
  });

  it('停留在「酒馆与创作 · 世界书」时切去任务模式，自动回退到首个可见域「连接与模型 · 连接配置」不留空屏', async () => {
    const { store, wrapper } = mountHub();
    store.appMode = 'roleplay';
    await nextTick();

    const dialogDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('酒馆与创作'));
    await dialogDomain?.trigger('click');
    const wbBtn = wrapper.findAll('.hub-sub-item').find((b) => b.text().includes('世界书'));
    await wbBtn?.trigger('click');
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('酒馆与创作 · 世界书');

    store.appMode = 'task';
    await nextTick();
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('连接与模型 · 连接配置');
    expect(wrapper.find('.sv-hub-inline-panel').exists()).toBe(false);
  });

  it('P1-2:弹窗模式上下文条可切模式预览且不改写 defaultAppMode，并统一承载 settingsMode/settingsError', async () => {
    const { store, wrapper } = mountHub();
    store.setAppMode = vi.fn((m) => { store.appMode = m; });
    store.defaultAppMode = 'roleplay';
    store.appMode = 'roleplay';
    await nextTick();

    const modeBar = wrapper.find('.sv-hub-context-bar');
    expect(modeBar.exists()).toBe(true);
    const taskBtn = modeBar.findAll('button').find((b) => b.text().includes('任务'));
    expect(taskBtn).toBeTruthy();
    await taskBtn?.trigger('click');
    expect(store.setAppMode).toHaveBeenCalledWith('task');
    expect(store.defaultAppMode).toBe('roleplay');

    store.settingsMode = 'roleplay';
    store.settingsError = '设置加载失败：网络中断';
    await nextTick();
    expect(wrapper.text()).toContain('正在切换为任务模式');
    expect(wrapper.text()).toContain('设置加载失败：网络中断');
  });
});

describe('SettingsHub · 工具面板原地内嵌与返回原位兜底', () => {
  beforeEach(() => {
    memStorage.clear();
  });

  it('在「酒馆与创作」点击世界书/提示词管理等工具项，原地切换右侧内容区且左侧导航常驻', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.settingsOpen = true;
    const wrapper = mount(SettingsHub);

    const dialogDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('酒馆与创作'));
    await dialogDomain?.trigger('click');
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('酒馆与创作 · 提示词注入');

    const wbBtn = wrapper.findAll('.hub-sub-item').find((b) => b.text().includes('世界书'));
    await wbBtn?.trigger('click');
    await nextTick();

    // 不关 Hub、不二次弹窗，右侧直接内嵌世界书
    expect(store.settingsOpen).toBe(true);
    expect(store.worldBooksOpen).toBe(false);
    expect(wrapper.find('.sv-hub-inline-panel').exists()).toBe(true);
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('酒馆与创作 · 世界书');

    // 再切回普通分区「用户设定」平滑退出内嵌态
    const personaBtn = wrapper.findAll('.hub-sub-item').find((b) => b.text().includes('用户设定'));
    await personaBtn?.trigger('click');
    await nextTick();
    expect(wrapper.find('.sv-hub-inline-panel').exists()).toBe(false);
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('酒馆与创作 · 用户设定与面具');
    wrapper.unmount();
  });

  it('通过 store.openPanelFromSettings 独立打开子面板再关闭时，仍正确还原设置位置', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.openPanelFromSettings('worldBooksOpen', 'dialog', 'prompt', true);
    await nextTick();
    expect(store.worldBooksOpen).toBe(true);
    expect(store.settingsOpen).toBe(false);

    store.worldBooksOpen = false;
    await nextTick();
    expect(store.settingsOpen).toBe(true);

    const restored = mount(SettingsHub);
    await nextTick();
    expect(restored.find('.sv-hub-content-title').text()).toBe('酒馆与创作 · 提示词注入');
    expect(store.settingsRestore).toBeNull();
    restored.unmount();
  });

  it('独立子面板跳往另一个子面板时顺延返回锚点，cancelSettingsReturn / openSettingsAt 均不误弹回', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.openPanelFromSettings('promptsOpen', 'dialog', 'prompt', true);
    await nextTick();

    store.worldBooksOpen = true;
    store.promptsOpen = false;
    await nextTick();
    expect(store.worldBooksOpen).toBe(true);
    expect(store.settingsOpen).toBe(false);

    store.worldBooksOpen = false;
    await nextTick();
    expect(store.settingsOpen).toBe(true);

    // cancelSettingsReturn 取消返回
    store.openPanelFromSettings('chatRecordsOpen', 'tools', 'ui', true);
    await nextTick();
    store.cancelSettingsReturn();
    store.chatRecordsOpen = false;
    await nextTick();
    expect(store.settingsOpen).toBe(false);

    // 显式 openSettingsAt 优先于旧返回位置
    store.openPanelFromSettings('assetsOpen', 'dialog', 'prompt', true);
    await nextTick();
    store.assetsOpen = false;
    store.appMode = 'task';
    store.openSettingsAt('flow');
    await nextTick();
    expect(store.settingsOpen).toBe(true);
    const flowHub = mount(SettingsHub);
    await nextTick();
    expect(flowHub.find('.sv-hub-content-title').text()).toBe('Agent 与任务 · 执行流程');
    flowHub.unmount();
  });

  it('退出确认已打开时关闭子面板不抢开综合设置', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.openPanelFromSettings('scriptsOpen', 'tools', 'ui');
    await nextTick();
    store.exitConfirmOpen = true;
    store.scriptsOpen = false;
    await nextTick();
    expect(store.settingsOpen).toBe(false);
  });

  it('「正则与脚本」收归「酒馆与创作」，「高级与关于」中的 5 个开发者调试工具默认折叠可一键展开', async () => {
    const { wrapper } = mountHub();

    const dialogDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('酒馆与创作'));
    await dialogDomain?.trigger('click');
    const dialogLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(dialogLabels.some((l) => l.includes('正则与脚本'))).toBe(true);

    const aboutDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('高级与关于'));
    await aboutDomain?.trigger('click');

    // 默认折叠：只展示「版本与更新」和「关于与教程」，不直接暴露 5 个底层调试项
    const collapsedLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    expect(collapsedLabels).toEqual(['版本与更新', '关于与教程']);
    const toggle = wrapper.find('.hub-dev-toggle');
    expect(toggle.exists()).toBe(true);
    expect(toggle.text()).toContain('开发者调试工具');

    // 点开后展开全部 5 个底层调试工具并附中文说明
    await toggle.trigger('click');
    const expandedLabels = wrapper.findAll('.hub-sub-item').map((it) => it.text());
    for (const devLabel of ['优化面板', '提示词管理（旧版6层）', '契约编辑', '宏调试', '事件监控']) {
      expect(expandedLabels.some((l) => l.includes(devLabel)), `展开后应包含 ${devLabel}`).toBe(true);
    }
    wrapper.unmount();
  });

  it('手机端方案 A：顶栏内嵌紧凑模式切换，单行域 Tab + 二级胶囊，不再渲染冗余目录抽屉与自定义快捷栏', async () => {
    const { store, wrapper } = mountHub();
    store.setAppMode = vi.fn((m) => { store.appMode = m; });
    store.defaultAppMode = 'roleplay';
    store.appMode = 'roleplay';
    await nextTick();

    // 不再有「全部目录」胶囊墙与「自定义快捷栏」
    expect(wrapper.find('.sv-hub-mobile-catalog').exists()).toBe(false);
    expect(wrapper.find('.sv-hub-mobile-quickbar').exists()).toBe(false);
    expect(wrapper.find('.sv-hub-domains').exists()).toBe(true);

    // 顶栏手机模式切换可一键切至任务模式且不改写 defaultAppMode
    const mobileTaskBtn = wrapper
      .findAll('.sv-hub-mobile-mode-btn')
      .find((b) => b.text().includes('任务'));
    expect(mobileTaskBtn).toBeTruthy();
    await mobileTaskBtn?.trigger('click');
    expect(store.setAppMode).toHaveBeenCalledWith('task');
    expect(store.defaultAppMode).toBe('roleplay');

    // 切回角色扮演时，停留在「Agent 与任务」自动回退至「连接与模型 · 连接配置」不留空屏
    const agentDomain = wrapper
      .findAll('.sv-hub-nav-item')
      .find((b) => b.text().includes('Agent 与任务'));
    await agentDomain?.trigger('click');
    expect(wrapper.find('.sv-hub-content-title').text()).toContain('Agent 与任务');

    const mobileRpBtn = wrapper
      .findAll('.sv-hub-mobile-mode-btn')
      .find((b) => b.text().includes('角色扮演'));
    await mobileRpBtn?.trigger('click');
    await nextTick();
    expect(wrapper.find('.sv-hub-content-title').text()).toBe('连接与模型 · 连接配置');
    wrapper.unmount();
  });

  it('settingsHubMeta 与 useSettingsHubNav 子模块独立边界正确', () => {
    expect(resolveSectionKey('model')).toBe('api');
    expect(resolveSectionKey('sync')).toBe('sync');
    expect(formatBuildInfoText(null)).toBe('');
    expect(typeof useSettingsHubNav).toBe('function');
  });
});
