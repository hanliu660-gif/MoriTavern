import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createSSRApp, h, type Component } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { createPinia, setActivePinia } from 'pinia';
import { useConnectionProfiles } from '../../composables/useConnectionProfiles';
import { useDataManager } from '../../composables/useDataManager';
import { createPluginBridge, PLUGINS } from '../../extensions/bootstrap';
import { useAppStore } from '../../store';
import { useGenSettingsStore } from '../../stores/genSettings';
import ConnectionProfilesSection from './ConnectionProfilesSection.vue';
import DataManagementSection from './DataManagementSection.vue';
import GenParamsSection from './GenParamsSection.vue';
import MemoryRules from '../MemoryRules.vue';
import UiSection from './UiSection.vue';
import UserPersonaSection from './UserPersonaSection.vue';
import SettingsModal from '../SettingsModal.vue';

// 设置区组件冒烟测试:项目无 jsdom / @vue/test-utils,沿用 CacheHealthPanel.test.ts 的
// SSR 模式(createSSRApp + renderToString)。SSR 不触发 onMounted,因此各 section
// 的数据加载不会真正发请求;此处只验证「渲染不炸 + 关键文案存在 + show 开关生效」。

// node 环境无 localStorage,而 store 初始化即访问(HTML 渲染记忆 / 脚本授权存储),补内存桩
const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

/** 以 pinia 上下文 SSR 渲染组件为 HTML 字符串(可传入共享 pinia:组件内部读 store
 *  的用例需要在渲染前设定 配置状态,与 beforeEach 的活动 pinia 必须是同一个) */
async function render(
  comp: Component,
  props: Record<string, unknown> = {},
  pinia?: ReturnType<typeof createPinia>,
): Promise<string> {
  const app = createSSRApp({ render: () => h(comp, props) });
  const state = pinia ?? createPinia();
  app.use(state);
  if (props.activeSection !== 'extensions') return renderToString(app);
  const bridge = createPluginBridge(useAppStore(state));
  app.provide(PLUGINS, bridge);
  try {
    return await renderToString(app);
  } finally {
    bridge.release();
  }
}

/** 剥掉 SSR 输出里的 HTML 注释(dev 模式注释会进 HTML;断言「某块未渲染」时
 *  源码注释里的同名文案会误伤,先剥注释再断言) */
const stripComments = (html: string): string => html.replace(/<!--[\s\S]*?-->/g, '');

/** 连接能力位缺省档(2026-10-02 视觉能力包 D1;fixture 用,具体用例再按需覆盖) */
const noCaps = {
  supports_vision: false,
  supports_structured_output: false,
  supports_prefix_completion: false,
  supports_mid_conversation_system: false,
  image_auto_split: false,
} as const;

beforeEach(() => {
  // composable 在测试直接调用(构造 prop 状态)时需要活动 pinia
  setActivePinia(createPinia());
});

describe('ConnectionProfilesSection(连接配置区)', () => {
  it('渲染连接列表:默认单选 / 密钥掩码占位 / 停用行不可选为默认', async () => {
    const state = useConnectionProfiles();
    state.drafts.value = [
      {
        id: 'c1', name: '主连接', connector_type: 'openai-compatible',
        base_url: 'https://a.example/v1', model: 'ma', api_style: 'chat-completions',
        api_key: '', clearApiKey: false, enabled: true, api_key_masked: '****1111', has_api_key: true,
        ...noCaps,
      },
      {
        id: 'c2', name: '备用', connector_type: 'mock',
        base_url: '', model: '', api_style: 'anthropic',
        api_key: '', clearApiKey: false, enabled: false, api_key_masked: '', has_api_key: false,
        ...noCaps,
      },
    ];
    state.activeIndex.value = 0;
    const html = await render(ConnectionProfilesSection, { state });
    expect(html).toContain('聊天连接');
    expect(html).toContain('当前模型');
    const reading = stripComments(html);
    expect(reading).not.toMatch(/kd-conn-hero|kd-conn-summary|kd-conn-sticky-bar/);
    expect(reading).toContain('当前模型');
    expect(reading).not.toMatch(/当前默认主模型|默认模型|设为默认/);
    expect(reading).toContain('保存并应用');
    expect(reading).toContain('第一次连接');
    expect(reading).toContain('选择默认连接');
    expect(reading).toContain('真实对话可能收费');
    expect(reading).toContain('模型列表');
    expect(reading).toContain('编辑');
    expect(reading).toMatch(/id="conn-default-1"[^>]*disabled/);
    expect(html).toContain('主连接');
    expect(html).toContain('****1111'); // 密钥只回显掩码
    expect(html).toContain('OpenAI 兼容'); // 类型文案来自 api/labels.ts
    expect(html).toContain('接口格式'); // 方言下拉(接口方言批次)
    expect(html).toContain('Anthropic Messages'); // 方言文案来自 api/labels.ts
    expect(html).toContain('新增连接');
    expect(html).toContain('保存并应用');
    expect(html).toContain('aria-label="当前模型"');
    expect(html).not.toContain('任务模式默认连接');
    // 默认连接单选:第一行选中,停用的第二行不可选
    expect(html).toMatch(/id="conn-default-0"[^>]*checked/);
    expect(html).toMatch(/id="conn-default-1"[^>]*disabled/);
  });

  it('show=false 时根节点 display:none(embedded 模式按 activeSection 切换)', async () => {
    const state = useConnectionProfiles();
    const html = await render(ConnectionProfilesSection, { state, show: false });
    expect(html).toMatch(/display:\s*none/);
  });

  it('只展示能实际生效的模型能力', async () => {
    const state = useConnectionProfiles();
    state.addDraft();
    const html = stripComments(await render(ConnectionProfilesSection, { state }));
    expect(html).toContain('模型能力');
    expect(html).toContain('视觉输入');
    expect(html).toContain('大图自动拆分');
    expect(html).not.toMatch(/预留能力位|前缀续写/);
    expect(html).not.toContain('当前版本仅记录');
    // 逐连接三件套(2026-10-03 API 设置补全)进入模板
    expect(html).toContain('测试连接');
    expect(html).toContain('从 API 加载');
  });

  it('勾选能力位写入 patch(布尔全量下发;新建草稿缺省 false)', () => {
    const state = useConnectionProfiles();
    state.addDraft();
    const d = state.drafts.value[0];
    if (!d) throw new Error('addDraft 应产生一行草稿');
    const before = state.buildPatch().connections?.[0];
    expect(before?.supports_vision).toBe(false);
    expect(before?.image_auto_split).toBe(false);
    d.supports_vision = true;
    d.image_auto_split = true;
    const row = state.buildPatch().connections?.[0];
    expect(row?.supports_vision).toBe(true);
    expect(row?.image_auto_split).toBe(true);
    // 仅声明能力位随行全量下发(缺省 false,不被省略)
    expect(row?.supports_structured_output).toBe(false);
    expect(row?.supports_prefix_completion).toBe(false);
    expect(row?.supports_mid_conversation_system).toBe(false);
  });
});

describe('SettingsModal(壳 · 单模式)', () => {
  // IMPHUB 步骤 E:standalone 模态分支已删(生产无入口,原为旧深链接兜底),
  // 壳只保留供 阅读器 嵌入的一种形态。
  it('只渲染内容区:无遮罩无头部,首屏连接配置分区可见', async () => {
    const html = stripComments(await render(SettingsModal, { activeSection: 'connections' }));
    expect(html).toContain('sv-settings-embedded');
    expect(html).not.toContain('sv-modal-mask');
    expect(html).toContain('当前模型');
    expect(html).toContain('保存并应用');
    expect(html).not.toContain('预设导入 / 导出');
  });

  it('按 activeSection 只显示对应分区,常驻分区由 v-show 隐藏', async () => {
    const html = await render(SettingsModal, { activeSection: 'data' });
    expect(html).toContain('正在检查备份服务');
    expect(html).not.toContain('make-backup');
    expect(html).not.toContain('保存内容副本');
    expect(html).not.toContain('存储位置');
    const transfer = await render(SettingsModal, { activeSection: 'transfer' });
    expect(transfer).not.toContain('保存内容副本');
    expect(transfer).toContain('前往本机备份');
    expect(transfer).not.toContain('存储位置');
    const storage = await render(SettingsModal, { activeSection: 'storage' });
    expect(storage).toContain('存储位置');
    expect(storage).not.toContain('创建加密备份');
    // 首屏 API 分区同步挂载后常驻,切走时 display:none(不丢编辑态)
    expect(html).toMatch(/display:\s*none/);
  });

  it('扩展管理是唯一插件入口，旧分区键不会恢复任务设置', async () => {
    const html = await render(SettingsModal, { activeSection: 'extensions' });
    expect(html).toContain('aria-label="扩展管理"');
    for (const key of ['coding', 'agent', 'mcp', 'flow', 'vision', 'exec']) {
      const legacy = stripComments(await render(SettingsModal, { activeSection: key }));
      expect(legacy).not.toMatch(/MCP 服务|执行授权|任务模式|视觉与截图|编码能力包|运行时主提示词/);
    }
  });

  it('生成与预算分区专注生成参数(不再重复渲染 API 设置表单)', async () => {
    const html = stripComments(await render(SettingsModal, { activeSection: 'api' }));
    expect(html).not.toContain('API 设置');
    expect(html).toContain('生成参数');
    expect(html).toContain('随机性（Temperature）');
    // 旧的 `model` 分区键不再单独挂载生成参数——由 阅读器 重定向到 api
    const viaRetiredKey = stripComments(await render(SettingsModal, { activeSection: 'model' }));
    expect(viaRetiredKey).not.toContain('随机性（Temperature）');
  });

  it.each(['literary', 'prompt'])('旧分区 %s 不再挂载提示词编辑器', async (activeSection) => {
    const html = stripComments(await render(SettingsModal, { activeSection }));
    expect(html).not.toMatch(/文风与创作|文学增强|提示词注入|保存注入设置|角色系统提示词/);
  });

  it('装配:用户设定分区挂进壳(USERPERSONA-1,角色扮演专属)', async () => {
    const html = await render(SettingsModal, { activeSection: 'userPersona' });
    expect(html).toContain('我的身份');
    expect(html).toContain('启用面具');
    expect(html).toContain('面具与角色绑定');
    expect(html).toContain('随对话发给模型');
    expect(html).not.toContain('任务模式');
  });
});

describe('UserPersonaSection(用户设定区,角色扮演专属;USERPERSONA-1)', () => {
  it('面具初次加载不写入，说明应用范围', async () => {
    const html = await render(UserPersonaSection);
    expect(html).toContain('已关闭');
    expect(html).toContain('随对话发给模型');
    expect(html).toContain('我的面具');
    expect(html).toContain('disabled');
    expect(html).not.toContain('任务模式');
  });

  it('show=false 时根节点 display:none(embedded 模式按 activeSection 切换)', async () => {
    const html = await render(UserPersonaSection, { show: false });
    expect(html).toMatch(/display:\s*none/);
  });
});

describe('本机数据', () => {
  it('备份、导入导出与故障排查入口彼此独立', async () => {
    const about = await render(SettingsModal, { activeSection: 'about' });
    const tutorial = await render(SettingsModal, { activeSection: 'tutorial' });
    expect(about).toContain('软件许可');
    expect(about).toContain('当前版本');
    expect(about).not.toMatch(/安全模式|新手引导|检查更新/);
    expect(tutorial).toContain('打开新手引导');
    expect(tutorial).toContain('使用指南');
    expect(tutorial).not.toMatch(/检查更新|软件许可/);
    const rpPinia = createPinia();
    setActivePinia(rpPinia);
    const rpHtml = stripComments(await render(DataManagementSection, {}, rpPinia));
    expect(rpHtml).toContain('数据与备份');
    expect(rpHtml).toContain('多端同步');
    const transferHtml = stripComments(await render(DataManagementSection, { tab: 'transfer' }, rpPinia));
    expect(rpHtml).not.toContain('会话存档');
    expect(transferHtml).not.toContain('创建加密备份');
    expect(transferHtml).toContain('会话存档');
    expect(transferHtml).not.toContain('导出内容副本');
    expect(transferHtml).toContain('前往本机备份');
    // SSR 尚未得到本机服务回执。Linux、Windows 与 Android 的实际可用按钮另由 LibraryBackup.test 挂载验证。
    expect(rpHtml).toContain('正在检查备份服务');
    expect(rpHtml).not.toContain('创建加密备份');
    expect(rpHtml).not.toContain('从备份恢复');
    expect(rpHtml).not.toContain('自动备份');
    expect(rpHtml).not.toContain('一键整库备份');
    expect(rpHtml).not.toContain('导出酒馆 .jsonl');
    expect(rpHtml).not.toContain('安全模式');
    expect(rpHtml).not.toContain('回退快照');
    expect(rpHtml).not.toContain('清空当前会话');
    expect(rpHtml).not.toContain('全部聊天记录');
    expect(transferHtml).toContain('角色档案');
  });
});

describe('剧情变量', () => {
  it('变量参数随生成参数保存，不展示已退役的提示词编辑器', async () => {
    const html = stripComments(await render(GenParamsSection));
    for (const text of ['变量状态注入位置', '变量生成温度', '变量生成模型', '剧情变量']) {
      expect(html).toContain(text);
    }
    expect(html).not.toMatch(/反思提示词|保存提示词与变量|预设尾部提示词|搜索端点|运行时主提示词|AGENTS_RUNTIME|MCP|任务模式/);
  });

  it('设置加载失败时渲染错误条,而非静默(RTSPLIT-2)', async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    useGenSettingsStore().settingsError = '设置加载失败:网络断开';

    const html = stripComments(await render(GenParamsSection, {}, pinia));
    expect(html).toContain('设置加载失败:网络断开');
  });

});

describe('MemoryRules 记忆与归档', () => {
  it('渲染剧情推演词条同步两档开关(RPFLOW-2;角色档与全局档均默认关闭防污染角色卡)', async () => {
    const html = await render(MemoryRules);
    expect(html).toContain('归档写入角色世界书');
    expect(html).toContain('归档写入全局世界书');
    // 默认态由 store 缺省值决定(两档均为 false，避免后台归档静默污染角色卡内嵌世界书)
    expect(html).toMatch(/归档写入角色世界书[\s\S]*?<input type="checkbox"/);
    expect(html).toMatch(/归档写入全局世界书[\s\S]*?<input type="checkbox"/);
  });

  it('渲染记忆字符预算与容量上限两个 number 输入(填 0 不限制)', async () => {
    const html = await render(MemoryRules);
    expect(html).toContain('记忆字符预算');
    expect(html).toContain('记忆容量上限');
    expect(html).toContain('填 0 不限制');
    expect(html).toMatch(/max="20000"/);
    expect(html).toMatch(/max="10000"/);
  });

});

describe('GenParamsSection 回复设置', () => {
  it('show=false 时根节点 display:none(embedded 模式按 activeSection 切换)', async () => {
    const html = await render(GenParamsSection, { show: false });
    expect(html).toMatch(/display:\s*none/);
  });

  it('酒馆工具下可调工具循环，记忆规则移至记忆与压缩', async () => {
    const pinia = createPinia();
    useAppStore(pinia).setAgentMode('agent');
    const html = stripComments(await render(GenParamsSection, {}, pinia));
    expect(html).not.toMatch(/跨会话记忆|记忆容量上限|压缩与记忆规则/);
    expect(html).toContain('最大上下文窗口');
    expect(html).toContain('工具循环');
    expect(html).not.toMatch(/任务参数档位|子代理|墙钟预算/);
  });
});

describe('通知与工具', () => {
  it('只保留通知、回退快照、渲染深度和跨角色授权记录', async () => {
    const html = stripComments(await render(UiSection, { state: useDataManager() }));
    for (const name of ['后台生成完成通知', '工具回退快照', '前端渲染深度', '脚本授权记录', '暂无已授权角色卡']) {
      expect(html).toContain(name);
    }
    for (const old of ['自定义快捷栏', '配置按钮', 'Quick Bar', '生成诊断面板', '对话阅读排版', '主题与配色',
      '阅读与动效', '正文文字大小', '界面动效', '安全 HTML 渲染', '退出酒馆', '退出 MoriTavern', '已折叠', '任务模式']) {
      expect(html).not.toContain(old);
    }
    expect(html).not.toContain('type="range"');
  });
});
