// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { menuActions, messageActions, type Chat } from './menu';
import ReaderParams from './ReaderParams.vue';
import OptimizeModal from '../OptimizeModal.vue';

describe('阅读页的操作', () => {
  it('反复打开生成诊断都留在阅读页，工具箱不切换 HTML', () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    const toggleHtml = vi.fn();
    const chat = { store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat;
    const { trace, greeting } = menuActions(chat, vi.fn(), vi.fn(), toggleHtml);
    expect(greeting.label).toBe('更换开场');
    expect(greeting.detail).toContain('保留原会话');
    trace.run();
    expect(store.agentPanelOpen).toBe(true);
    trace.run();
    expect(store.agentPanelOpen).toBe(true);
    expect(toggleHtml).not.toHaveBeenCalled();
    store.callTraceOpen = true;
    store.collapseAgentPanel();
    store.openToolAuthorization();
    expect(store.agentPanelOpen).toBe(true);
    expect(store.callTraceOpen).toBe(false);
  });

  it('按楼层区分重发、续写与版本操作', () => {
    const choices = (role: string, last: boolean) => messageActions(role, last).map(([key]) => key);
    expect(choices('user', false)).toContain('resend');
    expect(choices('user', true)).not.toContain('continue');
    expect(choices('assistant', true)).toEqual(expect.arrayContaining(['regenerate', 'continue', 'illustrate']));
    expect(choices('assistant', false)).not.toContain('continue');
    expect(choices('assistant', false)).toContain('regenerate');
    expect(choices('system', false)).not.toContain('regenerate');
  });

  it('抽屉使用真实的生成模式与思考强度设置，不恢复任务权限', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    const setMode = vi.spyOn(store, 'setAgentMode').mockImplementation(() => {});
    store.agentMode = 'fast';
    const wrapper = mount(ReaderParams);
    expect(wrapper.find('[aria-label="工具权限"]').exists()).toBe(false);
    await wrapper.get('[data-mode="agent"]').trigger('click');
    expect(setMode).toHaveBeenCalledWith('agent');
    store.agentMode = 'agent';
    await wrapper.vm.$nextTick();
    expect(wrapper.find('[data-auth]').exists()).toBe(false);
  expect(wrapper.findAll('[data-mode]').map(el => el.attributes('data-mode'))).toEqual(['fast', 'deep', 'agent']);
    await wrapper.get('[data-effort="high"]').trigger('click');
    expect(store.reasoningEffort).toBe('high');
    expect(wrapper.get('[data-effort="high"]').attributes('aria-pressed')).toBe('true');
    wrapper.unmount();
  });
});

it('网页离开前说明真实草稿状态，保留继续阅读和离开两种选择', async () => {
  setActivePinia(createPinia());
  const { useComposerDraftsStore } = await import('../../stores/composerDrafts');
  const drafts = useComposerDraftsStore();
  vi.spyOn(drafts, 'exitDrafts').mockReturnValue({ text: 'unsafe', attachments: true });
  const { default: ReaderLeave } = await import('./ReaderLeave.vue');
  const w = mount(ReaderLeave, { props: { editing:true } });
  expect(w.text()).toContain('请先复制');
  expect(w.text()).toContain('附件');
  expect(w.text()).toContain('编辑');
  await w.get('.outline').trigger('click');
  expect(w.emitted('stay')).toHaveLength(1);
  expect(w.emitted('leave')).toBeUndefined();
  await w.get('.dangerFill').trigger('click');
  expect(w.emitted('leave')).toHaveLength(1);
  w.unmount();
});

it('把危险入口留给会话管理，按实际操作说明导出、续写和快捷栏', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const chat = { store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat;
  const { searchableActions, quickLabel } = await import('./menu');
  const actions = menuActions(chat, vi.fn(), vi.fn(), vi.fn());
  const keys = searchableActions(actions);
  expect(keys).toContain('manage');
  expect(keys).not.toContain('records');
  expect(keys).not.toContain('clear');
  expect(keys).not.toContain('greeting');
  expect(keys).not.toContain('exit');
  expect(keys).not.toContain('tasks');
  expect(keys).not.toContain('workspace');
  expect(actions.jsonl.detail).toContain('迁移');
  expect(actions.markdown.detail).toContain('只读');
  expect(actions.book.detail).toContain('只读');
  expect(quickLabel({kind:'builtin', label:'记忆'})).toBe('记忆');
  expect(quickLabel({kind:'prompt', label:'推进',autoSend:true})).toContain('立即发送');
  expect(quickLabel({kind:'prompt', label:'选项'})).toContain('填入');
  expect(messageActions('assistant',true).flat()).toContain('接着写');
  expect(messageActions('assistant',true).flat()).toContain('再生成一版');
  expect(messageActions('user',false).flat()).toContain('从这里分支重发');
});

it('阅读设置只有一个预设搜索结果，连接与高级参数分别落在原生分区', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const route = vi.spyOn(store, 'openSettingsAt').mockImplementation(() => {});
  const chat = { store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat;
  const items = menuActions(chat, vi.fn(), vi.fn(), vi.fn());
  const { searchableActions } = await import('./menu');
  expect(searchableActions(items).filter(k => ['preset','presets'].includes(k))).toEqual(['preset']);
  items.connections.run();
  expect(route).toHaveBeenLastCalledWith('connections');
  items.advanced.run();
  expect(route).toHaveBeenLastCalledWith('api');
});

it('设置分组直接列出全部独立分区，不嵌套旧目录或重复常用项', async () => {
  const menu = await import('./menu');
  const entries = menu.settingsGroups.flatMap(group => group.ids);
  expect(entries.filter(id => ['data','sync','backup'].includes(id))).toEqual(['data']);
  setActivePinia(createPinia());
  const items = menuActions({ store: useAppStore(), renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  expect(menu.searchableActions(items)
    .filter(id => ['data','sync','backup'].includes(id))).toEqual(['data']);
  expect(entries.length).toBe(new Set(entries).size);
  expect(items.ui.label).toBe('通知与工具');
  expect(items).not.toHaveProperty('interactive');
  expect(entries).not.toContain('interactive');
  expect(menu.searchableActions(items)).not.toContain('interactive');
  const { readPins } = await import('./toolbox');
  expect(readPins('["interactive","scriptPanel"]', [])).toEqual(['scriptPanel']);
  expect(menu.settingTitles.ui).toBeUndefined(); // 目录、搜索与标题共用菜单原名。
  expect(entries).toContain('diagnostics');
  expect(menu.toolGroups).toContainEqual(['检查与调试', 'promptInspector diagnostics']);
  expect(entries).toEqual(expect.arrayContaining([
    'preset','connections','theme','budget','mask','voice','imageGen','ui',
    'data','embedding','extensions','about','updates',
    'tutorial','diagnostics','custom','groupChat',
  ]));
  expect(entries.filter(k => ['all','settings','generation','appearance','connection','debug','roles','agent','flow','exec','mcp','coding','workbench','contracts','literary','prompt','vision','workspace','tasks'].includes(k))).toEqual([]);
});

it('扩展和聊天连接直达各自设置，旧入口已移除', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const route = vi.spyOn(store, 'openSettingsAt').mockImplementation(() => {});
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  expect(items).not.toHaveProperty('agent');
  expect(items).not.toHaveProperty('workbench');
  items.extensions.run();
  expect(route).toHaveBeenCalledWith('extensions');
  for (const key of ['contracts', 'literary', 'prompt']) expect(items).not.toHaveProperty(key);
  items.connections.run();
  expect(route).toHaveBeenCalledWith('connections');
});

it('设置及搜索的每个操作都有对应图标，旧综合设置不再参与搜索', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  const menu = await import('./menu');
  const { default: icons } = await import('./original/icons.svg?raw');
  for (const hidden of ['all','agent','flow','exec','mcp','coding','workbench','contracts','literary','prompt','vision','workspace','tasks']) {
    expect(menu.searchableActions(items)).not.toContain(hidden);
  }
  for (const item of Object.values(items)) expect(icons.includes('id="i-' + item.icon + '"'), item.icon).toBe(true);
});

it('阅读分区只显示所选表单，旧深链接和分区内返回都可以到达来源', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  const { default: ReaderSection } = await import('./ReaderSection.vue');
  const mountSection = () => mount(ReaderSection, { props: { items }, global: { stubs: { SettingsModal: true } } });
  store.openSettingsAt('about');
  const wrapper = mountSection();
  expect(wrapper.get('[role=dialog]').attributes('data-section')).toBe('about');
  expect(wrapper.find('.sv-hub-nav').exists()).toBe(false);
  store.openSettingsAt('updates');
  await wrapper.vm.$nextTick();
  expect(wrapper.get('[role=dialog]').attributes('data-section')).toBe('updates');
  await wrapper.get('[aria-label="上一级"]').trigger('click');
  expect(wrapper.get('[role=dialog]').attributes('data-section')).toBe('about');
  await wrapper.get('[aria-label="关闭"]').trigger('click');
  expect(store.settingsOpen).toBe(false);
  wrapper.unmount();
  store.settingsOpen = true;
  const direct = mountSection();
  expect(direct.emitted('index')).toHaveLength(1);
  expect(store.settingsOpen).toBe(false);
  direct.unmount();
});

it('连接退出被编辑器阻止时不替换当前分区', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const { inject, defineComponent } = await import('vue');
  const { CONNECTION_EXIT } = await import('../../composables/connectionExit');
  let stop!: () => void;
  const guard = vi.fn(async () => 'stay' as const);
  const form = defineComponent({
    setup() {
      const register = inject(CONNECTION_EXIT);
      if (!register) throw new Error('连接退出保护未注册');
      stop = register(guard);
      return () => null;
    },
  });
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  const { default: ReaderSection } = await import('./ReaderSection.vue');
  store.openSettingsAt('imageGen');
  const w = mount(ReaderSection, { props: { items }, global: { stubs: { SettingsModal: form } } });
  store.openSettingsAt('connections');
  await w.vm.$nextTick();
  await w.get('[aria-label="上一级"]').trigger('click');
  expect(w.get('[role=dialog]').attributes('data-section')).toBe('connections');
  expect(guard).toHaveBeenCalledOnce();
  expect(store.settingsOpen).toBe(true);
  stop();
  await w.get('[aria-label="上一级"]').trigger('click');
  expect(w.get('[role=dialog]').attributes('data-section')).toBe('imageGen');
  expect(store.settingsOpen).toBe(true);
  w.unmount();
});

it('预设与生成只保留三项，思考强度归入生成参数', async () => {
  const { toolGroups, toolTitles } = await import('./menu');
  expect(toolGroups.slice(0, 5).map(([title, keys]) =>
    [title, ...keys.split(' ').map(k => toolTitles[k] || k)])).toEqual([
    ['角色与身份','characters','character','mask','groupChat'],
    ['剧情与记忆','worldBooks','authorNote','memory','剧情回顾'],
    ['预设与生成','preset','模型与回复','上下文与缓存'],
    ['扩展与玩法','扩展管理','脚本面板','正则与脚本','quickReplies','phoneSim','画廊','imageGen','voice'],
    ['存档与分支','历史会话','branch','data'],
  ]);
  const ids = toolGroups.flatMap(([, keys]) => keys.split(' '));
  expect(ids).not.toContain('records');
  expect(ids).toEqual(expect.arrayContaining(['import','audio','extensions','promptInspector','diagnostics']));
  expect(new Set(ids).size).toBe(ids.length);
});

it('我的常用有独立顺序，取消最后一项后仍保留空列表，旧快捷栏不被改写', async () => {
  const { readPins } = await import('./toolbox');
  const initial = ['scripts','worldBooks','quickReplies','memory'];
  expect(readPins(null, initial)).toEqual(['scriptPanel','worldBooks','quickReplies','memory']);
  expect(readPins('[]', initial)).toEqual([]);
  expect(readPins('["reason","records","clear","unknown","scripts"]', initial)).toEqual(['scripts']);
  expect(readPins('["sync"]', initial)).toEqual(["data"]);
  expect(readPins('["backup","sync","data"]', initial)).toEqual(["data"]);
  expect(readPins('?', [])).toEqual(['scriptPanel','worldBooks','quickReplies','memory']);
  expect(readPins(null, ['memory','worldBooks'])).toEqual(['memory','worldBooks']);
  expect(initial[0]).toBe('scripts');
});

it('思考强度只在生成参数内设置，旧入口不再出现在搜索或常用中', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const { searchableActions, sections } = await import('./menu');
  const { availableTools } = await import('./toolbox');
  expect(availableTools).not.toContain('reason');
  expect(searchableActions({})).not.toContain('reason');
  expect(sections).not.toHaveProperty('reason');
  const page = mount(ReaderParams);
  await page.get('[data-effort="medium"]').trigger('click');
  expect(store.reasoningEffort).toBe('medium');
  expect(page.get('[data-effort="medium"]').attributes('aria-pressed')).toBe('true');
  page.unmount();
});

it('设置和搜索各保留一处模型与连接、一处上下文与缓存，工具箱旧收藏仍能直达', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const route = vi.spyOn(store, 'openSettingsAt').mockImplementation(() => {});
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  const { settingsGroups, searchableActions } = await import('./menu');
  for (const keys of [settingsGroups.flatMap(g => g.ids), searchableActions(items)]) {
    expect(keys.filter(k => ['model','connections'].includes(k))).toEqual(['connections']);
    expect(keys.filter(k => ['budget','optimize','routeGuard'].includes(k))).toEqual(['budget']);
  }
  expect(items.connections.label).toBe('模型与回复');
  expect(items.budget.label).toBe('上下文与缓存');
  items.model.run();
  expect(route).toHaveBeenCalledWith('connections');
});

it('阅读页保留用量与缓存，跳过一键体检、提示词检查和重复的记忆编辑器', async () => {
  setActivePinia(createPinia());
  const pane = mount(OptimizeModal, { props: { reader: true }, global: {
    stubs: { CacheHealthPanel: true, MemoryPanel: true, CompactionPanel: true },
  } });
  expect(pane.find('cache-health-panel-stub').exists()).toBe(true);
  expect(pane.find('memory-panel-stub,compaction-panel-stub').exists()).toBe(false);
  expect(pane.text()).not.toMatch(/智能上下文体检|一键优化|提示词检查/);
  expect(pane.text()).toContain('上下文与缓存');
  pane.unmount();
});

it('读取运行值，临时切换不写连接，失败不改选中值，有草稿时禁止切换', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const api = await import('../../api');
  const { flushPromises } = await import('@vue/test-utils');
  const { default: ReaderModel } = await import('./ReaderModel.vue');
  const get = vi.spyOn(api, 'getModel').mockResolvedValue('临时模型');
  const save = vi.spyOn(store, 'saveSettingsAndRead');
  const change = vi.spyOn(store, 'switchModel').mockRejectedValueOnce(new Error('示例失败'))
    .mockImplementationOnce(async m => { store.model = m; return true; });
  const pane = mount(ReaderModel, { props: {
    connection: { name: '示例', model: '已保存' }, cached: ['可选'], switching: false,
    saving: false, pending: false, revision: 0,
  } });
  try {
    await flushPromises();
    expect(pane.get('strong').text()).toBe('临时模型');
    await pane.get('.now button').trigger('click');
    await pane.findAll('.models button')[2].trigger('click');
    await flushPromises();
    expect(pane.get('strong').text()).toBe('临时模型');
    expect(pane.get('[role=status]').text()).toContain('失败');
    await pane.findAll('.models button')[2].trigger('click');
    await flushPromises();
    expect(pane.get('strong').text()).toBe('可选');
    expect(save).not.toHaveBeenCalled();
    await pane.setProps({ pending: true });
    expect(pane.get('.now button').attributes('disabled')).toBeDefined();
    get.mockResolvedValue('已保存');
    await pane.setProps({ revision: 1, pending: false });
    await flushPromises();
    expect(pane.get('strong').text()).toBe('已保存');
    expect(pane.text()).not.toContain('临时切换中');
    get.mockRejectedValueOnce(new Error('读取失败'));
    await pane.setProps({ revision: 2 });
    await flushPromises();
    expect(pane.get('strong').text()).toBe('暂时无法读取');
  } finally {
    pane.unmount();
    get.mockRestore();
    change.mockRestore();
    save.mockRestore();
  }
});

it('模型切换完成后，先前发起的慢查询不能把状态改回去', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const api = await import('../../api');
  let finish!: (value: string) => void;
  const get = vi.spyOn(api, 'getModel').mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  const change = vi.spyOn(api, 'switchModel').mockResolvedValue({ changed: true, model: '新选择' });
  try {
    const stale = store.loadModel();
    await store.switchModel('新选择');
    finish('原选择');
    await stale;
    expect(store.model).toBe('新选择');
  } finally {
    get.mockRestore();
    change.mockRestore();
  }
});

it('旧同步直达只占一个返回层级，导入结束回到导入导出页', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const items = menuActions({ store, renderHtml: ref(false), currentScriptAuthorized: ref(false) } as Chat, vi.fn(), vi.fn(), vi.fn());
  const { default: ReaderSection } = await import('./ReaderSection.vue');
  const { default: DataManagementSection } = await import('../settings/DataManagementSection.vue');
  const open = () => mount(ReaderSection, { props: { items }, global: { stubs: { SettingsModal: true } } });
  store.openSettingsAt('about');
  const wrapper = open();
  store.openSettingsAt('sync', 'lan');
  await wrapper.vm.$nextTick();
  expect(wrapper.get('h2').text()).toBe('数据与备份');
  const page = mount(DataManagementSection, { props: { reader: true, tab: 'sync' } });
  expect(page.get('[aria-pressed=true]').text()).toBe('多端同步');
  await page.get('.data-nav button:nth-child(3)').trigger('click');
  expect(wrapper.get('[role=dialog]').attributes('data-section')).toBe('transfer');
  await wrapper.get('[aria-label="上一级"]').trigger('click');
  expect(wrapper.get('[role=dialog]').attributes('data-section')).toBe('about');
  wrapper.unmount();
  store.openSettingsAt('transfer');
  const origin = open();
  await page.setProps({ tab: 'transfer' });
  await page.get('.file-link').trigger('click');
  expect(store.settingsOpen).toBe(false);
  expect(store.importBundleOpen).toBe(true);
  origin.unmount();
  store.importBundleOpen = false;
  await page.vm.$nextTick();
  expect(store.settingsOpen).toBe(true);
  const restored = open();
  expect(restored.get('[role=dialog]').attributes('data-section')).toBe('transfer');
  restored.unmount();
  page.unmount();
});

it('历史失败时停用影响会话的菜单项，仍可查看诊断', () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const chat = {
    store: { ...store, chatUnavailable: true, currentCharacterId: 'c', currentSessionId: 's', messages: [{}] },
    renderHtml: ref(false), currentScriptAuthorized: ref(false),
  } as Chat;
  const menu = menuActions(chat, vi.fn(), vi.fn(), vi.fn());
  for (const action of [menu.new, menu.rename, menu.clear, menu.greeting]) expect(action.disabled).toBe(true);
  expect(menu.trace.disabled).toBe(false);
});
