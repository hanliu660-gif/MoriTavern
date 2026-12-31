// @vitest-environment happy-dom
import { nextTick } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { settingsHarness } from './settingsHarness.test-helpers';
import { MODALS, MODAL_FLAGS } from '../../modals';
import { useAppStore } from '../../store';
import { STEP_COPY } from '../../utils/tutorialCopy';
import { PANEL_STORE_FLAG, type SettingsSectionKey, type TutorialPanelKey } from '../../onboarding';
import { INLINE_PANEL_FLAG } from '../settings/inlinePanels';
import { dataTabs, isDataTab, resolveSectionKey, formatBuildInfoText } from '../settings/settingsRoutes';
import { settingsGroups, sections } from './menu';

vi.mock('../SettingsModal.vue', () => ({ default: {
  props: ['activeSection'], template: '<div class="body">{{ activeSection }}<input aria-label="草稿"></div>',
} }));
enableAutoUnmount(afterEach);
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
});
afterEach(() => { vi.restoreAllMocks(); document.body.replaceChildren(); });
const navigate = (detail: Record<string, string>) => window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail }));

describe('实际阅读目录与业务分区', () => {
  it('预设只有一个选择入口，旧编辑器不能再由设置、搜索或弹窗注册表打开', async () => {
    const { index, items, store } = settingsHarness();
    const host = index();
    for (const id of ['contracts', 'prompt', 'literary']) {
      expect(items).not.toHaveProperty(id);
      expect(host.find('[data-entry="' + id + '"]').exists()).toBe(false);
    }
    expect(MODAL_FLAGS).not.toContain('contractsOpen');
    expect(store).not.toHaveProperty('contractsOpen');
    expect(INLINE_PANEL_FLAG).not.toHaveProperty('contracts');
    for (const term of ['契约编辑', '剧情变量契约', '提示词注入', '文风与创作']) {
      await host.get('input[type=search]').setValue(term);
      expect(host.findAll('[data-entry]')).toHaveLength(0);
    }
    await host.get('input[type=search]').setValue('预设');
    expect(host.findAll('[data-entry=preset]')).toHaveLength(1);
    await host.get('[data-entry=preset]').trigger('click');
    expect(host.emitted('open')?.at(-1)).toEqual(['preset']);
  });

  it('旧提示词定位只打开酒馆预设选择，不显示空白设置页', async () => {
    const { store, section } = settingsHarness();
    store.openSettingsAt('prompt');
    const view = section();
    await nextTick();
    expect(view.emitted('preset')).toHaveLength(1);
    expect(view.find('.readerSection').exists()).toBe(false);
    expect(store.settingsOpen).toBe(false);
    expect(store.settingsNav).toBeNull();
  });

  it('六组入口有对应标题和可访问名称，已废弃偏好不能切到旧界面', () => {
    localStorage.setItem('appMode','task');
    const { index, store } = settingsHarness();
    const host = index();
    expect(host.get('[role=dialog]').attributes('aria-label')).toBe('设置');
    expect(host.findAll('.settingGroup').map(h => h.text())).toEqual([
      '模型与生成','角色与创作','外观与体验','扩展与工具','数据与记忆','帮助与应用',
    ]);
    expect(host.findAll('.settingsShelf')).toHaveLength(6);
    for (const group of host.findAll('.settingsShelf')) {
      const buttons = group.findAll('[data-entry]');
      expect(buttons.length).toBeGreaterThan(0);
      for (const button of buttons) expect(button.attributes('aria-label')?.trim()).toBeTruthy();
    }
    expect(host.text()).not.toMatch(/任务模式|授权与命令执行|编码能力包|旧版6层|通用插件/);
    expect(store).not.toHaveProperty('appMode');
    expect(MODAL_FLAGS).not.toContain('settingsOpen');
  });
  it('首项连接和回复同级，旧 model 深链直达回复', async () => {
    const { index, section, store, items } = settingsHarness();
    const catalog = index();
    expect(catalog.get('[data-entry]').attributes('data-entry')).toBe('connections');
    items.connections.run();
    const view = section();
    expect(view.get('.body').text()).toBe('connections');
    expect(view.get('h2').text()).toBe('模型与回复');
    store.openSettingsAt('model');
    await nextTick();
    expect(view.get('.body').text()).toBe('api');
    expect(view.get('h2').text()).toBe('模型与回复');
    await view.get('[aria-label=上一级]').trigger('click');
    expect(store.settingsOpen).toBe(false);
  });
  it('目录、空搜索、命中与取消都不触发误操作，来源保留过滤条件', async () => {
    const {index,store} = settingsHarness();
    const host = index();
    const search = host.get('input[type=search]');
    await search.setValue('旧版6层');
    expect(host.text()).toContain('没有找到相关设置');
    expect(host.findAll('[data-entry]')).toHaveLength(0);
    await search.setValue('生图工作台');
    const hits = host.findAll('[data-entry]');
    expect(hits).toHaveLength(1);
    await hits[0].trigger('click');
    expect(host.emitted('search')?.at(-1)).toEqual(['生图工作台']);
    expect(host.emitted('open')?.at(-1)).toEqual(['imageGen']);
    await search.setValue('');
    expect(host.findAll('.settingsShelf')).toHaveLength(6);
    await host.get('[aria-label=返回]').trigger('click');
    expect(host.emitted('back')).toHaveLength(1);
    expect(store.settingsOpen).toBe(false);
  });
  it('每个分组可直接打开末项，移动预览不会残留第二个目录', async () => {
    const {index} = settingsHarness();
    const host = index();
    for (const group of settingsGroups) {
      const id = group.ids.at(-1)!;
      const button = host.get('[data-entry="'+id+'"]');
      expect(button.text()).not.toBe('');
      if (button.attributes('disabled') == null) {
        await button.trigger('click');
        expect(host.emitted('open')?.at(-1)).toEqual([id]);
      }
    }
    expect(host.findAll('[role=dialog]')).toHaveLength(1);
  });
  it('角色、脚本、预设与排错项只在对应组出现一次，搜索可达', async () => {
    const {index} = settingsHarness();
    const host = index();
    for (const [id,group] of [['scripts',1],['preset',1],['mask',1],['diagnostics',5],['budget',0],['character',1]]) {
      const sel='[data-entry="'+id+'"]';
      const shelf=host.findAll('.settingsShelf')[Number(group)];
      const label=shelf.get(sel).attributes('aria-label');
      expect(host.findAll(sel)).toHaveLength(1);
      await host.get('input').setValue(label);
      expect(host.findAll(sel)).toHaveLength(1);
      await host.get('input').setValue('');
    }
  });
  it('生图直达，设置失败显示且不覆盖表单', async () => {
    const {store, section} = settingsHarness();
    store.openSettingsAt('imageGen');
    const view = section();
    expect(view.get('h2').text()).toBe('生图工作台');
    await view.get('input').setValue('草稿内容');
    store.settingsError = '设置加载失败，连接中断';
    await nextTick();
    expect(view.get('[role=alert]').text()).toBe(store.settingsError);
    expect(view.get<HTMLInputElement>('input').element.value).toBe('草稿内容');
  });
  it('挂载前请求只消费一次，关闭后手工再打开回到目录', async () => {
    const {store, section} = settingsHarness();
    store.openSettingsAt('ui');
    const first = section();
    expect(first.get('.body').text()).toBe('ui');
    expect(store.settingsNav).toBeNull();
    await first.get('[aria-label=关闭]').trigger('click');
    first.unmount();
    store.settingsOpen = true;
    const second = section();
    expect(second.emitted('index')).toHaveLength(1);
    expect(second.find('[role=dialog]').exists()).toBe(false);
    expect(store.settingsOpen).toBe(false);
  });
  it('重复定位同一页有新请求编号且不会堆叠返回栈', async () => {
    const {store, section} = settingsHarness();
    store.openSettingsAt('ui');
    const first = store.settingsNav?.nonce ?? -1;
    const view = section();
    store.openSettingsAt('ui');
    expect(store.settingsNav?.nonce ?? -1).toBeGreaterThan(first);
    await nextTick();
    expect(store.settingsNav).toBeNull();
    await view.get('[aria-label=上一级]').trigger('click');
    expect(store.settingsOpen).toBe(false);
  });
  it('失效分区、非分区菜单项和原型属性不替换现有内容', async () => {
    const {store, section} = settingsHarness();
    store.openSettingsAt('about');
    const view=section();
    const input=view.get<HTMLInputElement>('input');
    await input.setValue('保留');
    for (const bad of ['retired','interactive','__proto__','constructor','toString']) {
      store.openSettingsAt(bad as SettingsSectionKey);
      await nextTick();
      expect(store.settingsNav).toBeNull();
      expect(view.get('.body').text()).toBe('about');
      expect(view.get('input').element).toBe(input.element);
      expect(input.element.value).toBe('保留');
    }
  });
  it('首次跳转失效也可回到目录，不留下无内容的遮罩', () => {
    const {store, section} = settingsHarness();
    store.openSettingsAt('retired' as SettingsSectionKey);
    const view=section();
    expect(store.settingsOpen).toBe(false);
    expect(view.emitted('index')).toHaveLength(1);
  });
  it('无效工具请求会被消费，原型键和错误键均不触发弹窗', async () => {
    const {store, section}=settingsHarness();
    store.openSettingsAt('about');
    const view=section();
    for(const id of ['typo','__proto__','constructor','toString']) {
      store.openSettingsPanel(id as TutorialPanelKey);
      await nextTick();
      expect(store.settingsNav).toBeNull();
      expect(store.settingsOpen).toBe(true);
      expect(view.get('.body').text()).toBe('about');
    }
  });
  it('跨分区跳转后回到原滚动位置，同级数据切换只需返回一次', async () => {
    const {store, section}=settingsHarness();
    store.openSettingsAt('about');
    const view=section();
    const body=view.get('.sectionBody').element;
    body.scrollTop=87;
    for(const key of ['data','sync','storage','transfer']) {
      navigate({section:key});
      await nextTick();
      expect(view.get('.body').text()).toBe(key);
      expect(view.get('.readerSection').classes()).toContain('readerData');
    }
    await view.get('[aria-label=上一级]').trigger('click');
    await nextTick();
    expect(view.get('.body').text()).toBe('about');
    expect(body.scrollTop).toBe(87);
  });
});


describe('统一注册工具与教程入口', () => {
  it('独立面板与按需加载的组件一一对应', () => {
    const flags = Object.values(INLINE_PANEL_FLAG);
    expect(flags).toHaveLength(11);
    expect(flags).not.toContain('contractsOpen');
    expect(new Set(flags).size).toBe(flags.length);
    for (const flag of flags) {
      const target = MODALS.filter(x=> x.flag === flag);
      expect(target).toHaveLength(1);
      expect(target[0].component).toHaveProperty('__asyncLoader');
    }
  });
  it('教程的导航标签对应真实分组和正确的表单', () => {
    const steps = Object.values(STEP_COPY).filter(s=>s.nav);
    expect(steps).toHaveLength(5);
    for (const step of steps) {
      setActivePinia(createPinia());
      const { store, section, items } = settingsHarness();
      const nav = step.nav!;
      const id = nav.kind === 'section' ? (isDataTab(nav.section) ? 'data' : nav.section === 'prompt' ? 'preset' : nav.section) :
        nav.panel === 'importBundle' ? 'data' : nav.panel;
      const group=settingsGroups.find(g => g.ids.includes(id));
      if (!group) throw new Error('没有匹配的设置分组');
      if(nav.kind === 'section') store.openSettingsAt(nav.section);
      else store.openSettingsPanel(nav.panel);
      const view=section();
      expect(store.settingsNav).toBeNull();
      if (nav.kind === 'section' && nav.section === 'prompt') {
        expect(view.emitted('preset')).toHaveLength(1);
        expect(step.navLabel).toBe(group.title + ' · ' + sections.preset[0]);
      } else if (nav.kind==='section') {
        expect(view.get('.body').text()).toBe(nav.section);
        const heading = view.get('h2').text();
        const title = isDataTab(nav.section) ? heading + ' · ' + dataTabs[nav.section] : heading;
        expect(step.navLabel).toBe(group.title + ' · ' + title);
      } else {
        expect(store[PANEL_STORE_FLAG[nav.panel]]).toBe(true);
        const title = nav.panel==='importBundle' ? items.data.label + ' · ' + dataTabs.transfer : items[nav.panel].label;
        expect(step.navLabel).toBe(group.title + ' · ' + title);
      }
      view.unmount();
    }
  });
  it('面板直达不创建第二个编辑器，导入结束回到数据页，其余关闭直接返回', async () => {
    for (const [key,flag] of Object.entries(PANEL_STORE_FLAG)) {
      setActivePinia(createPinia());
      const {store, section}=settingsHarness();
      store.openSettingsPanel(key as TutorialPanelKey);
      const view=section();
      await nextTick();
      expect(store[flag]).toBe(true);
      expect(store.settingsOpen).toBe(false);
      expect(view.find('[role=dialog]').exists()).toBe(false);
      store[flag]=false;
      await nextTick();
      expect(store.settingsOpen).toBe(key==='importBundle');
      if(key==='importBundle') expect(view.get('.body').text()).toBe('transfer');
      view.unmount();
    }
  });
  it('教程从设置带到独立面板，返回时保留表单状态及焦点', async () => {
    const {store,section}=settingsHarness();
    store.openSettingsAt('api');
    const view=section();
    await nextTick();
    const input=view.get<HTMLInputElement>('input');
    await input.setValue('未保存');
    input.element.focus();
    store.openSettingsPanel('memory');
    await nextTick();
    expect(store.memoryOpen).toBe(true);
    expect(store.settingsOpen).toBe(false);
    expect(view.get('.readerSectionMask').attributes()).toHaveProperty('inert');
    store.memoryOpen=false;
    await nextTick();await nextTick();
    expect(store.settingsOpen).toBe(true);
    expect(view.get('input').element).toBe(input.element);
    expect(input.element.value).toBe('未保存');
    expect(document.activeElement).toBe(input.element);
    expect(view.get('.readerSectionMask').attributes()).not.toHaveProperty('inert');
  });
  it('所有内层工具能打开、回到触发上下文且不重复挂载', async () => {
    const {store,section}=settingsHarness();
    store.openSettingsAt('api');
    const view=section();
    for(const [key,flag] of Object.entries(INLINE_PANEL_FLAG)){
      navigate({action:key});
      await nextTick();
      expect(store[flag]).toBe(true);
      expect(store.settingsOpen).toBe(false);
      expect(store.readerSettingsSuspended).toBe(true);
      expect(view.findAll('.body')).toHaveLength(1);
      store[flag]=false;
      await nextTick();
      expect(store.settingsOpen).toBe(true);
      expect(view.get('.body').text()).toBe(key==='importBundle' ? 'transfer' : 'api');
      store.openSettingsAt('api');
      await nextTick();
    }
  });
  it('未挂载时独立面板的返回定位也会消费', async ()=>{
    const {store,section}=settingsHarness();
    store.openPanelFromSettings('worldBooksOpen','reader','api',true);
    await nextTick();
    expect(store.worldBooksOpen).toBe(true);
    expect(store.settingsOpen).toBe(false);
    store.worldBooksOpen=false;
    await nextTick();
    expect(store.settingsOpen).toBe(true);
    const view=section();
    expect(view.get('h2').text()).toBe('模型与回复');
    expect(store.settingsRestore).toBeNull();
  });
  it('工具之间接力，取消返回和显式定位优先于原有位置', async ()=>{
    const {store,section}=settingsHarness();
    store.openPanelFromSettings('scriptsOpen','reader','api',true);
    await nextTick();
    store.worldBooksOpen=true;
    store.scriptsOpen=false;
    await nextTick();
    expect(store.settingsOpen).toBe(false);
    store.worldBooksOpen=false;
    await nextTick();
    expect(store.settingsOpen).toBe(true);
    store.openPanelFromSettings('characterHubOpen','reader','ui',true);
    await nextTick();
    store.cancelSettingsReturn();
    store.characterHubOpen=false;
    await nextTick();
    expect(store.settingsOpen).toBe(false);
    store.openPanelFromSettings('imageGalleryOpen','reader','api',true);
    await nextTick();
    store.imageGalleryOpen=false;
    store.openSettingsAt('extensions');
    await nextTick();
    expect(store.settingsOpen).toBe(true);
    const view=section();
    expect(view.get('h2').text()).toBe('扩展管理');
    expect(store.settingsRestore).toBeNull();
  });
  it('退出确认出现后关闭子面板不抢开设置', async () => {
    const store=useAppStore();
    store.openPanelFromSettings('scriptsOpen','reader','ui');
    await nextTick();
    store.exitConfirmOpen=true;
    store.scriptsOpen=false;
    await nextTick();
    expect(store.settingsOpen).toBe(false);
  });
  it('真实分区只显示一个内容区，慢速重复访问时标题与操作一致', async ()=>{
    const {store,section,items}=settingsHarness();
    store.openSettingsAt('about');
    const view=section();
    for(const id of ['extensions','ui','about','imageGen','embedding','ui','extensions'] as const) {
      items[id].run();
      await nextTick();
      expect(view.get('[role=dialog]').attributes('aria-label')).toBe(items[id].label);
      expect(view.get('[role=dialog]').attributes('data-section')).toBe(id);
      expect(view.get('.body').text()).toBe(id);
      expect(view.findAll('.body')).toHaveLength(1);
    }
  });
  it('同一节内的系统返回一次只退一步，最后关闭设置', async () => {
    const {store,section}=settingsHarness();
    store.openSettingsAt('about');
    const view=section();
    store.openSettingsAt('updates');
    await nextTick();await nextTick();
    view.get<HTMLInputElement>('input').element.focus();
    const back = () => window.dispatchEvent(new CustomEvent('kedai:back', {cancelable:true}));
    expect(back()).toBe(false);
    await nextTick();
    expect(view.get('.body').text()).toBe('about');
    expect(store.settingsOpen).toBe(true);
    view.get<HTMLInputElement>('input').element.focus();
    expect(back()).toBe(false);
    expect(store.settingsOpen).toBe(false);
  });
  it('不同资料分区引用自己的页签，非数据键不能通过原型命中', () => {
    expect(Object.keys(dataTabs)).toEqual(['data','sync','transfer','storage']);
    expect(isDataTab('constructor')).toBe(false);
    expect(isDataTab('memory')).toBe(false);
  });
});


it('兼容旧预算入口，补丁构建标识迁回版本页', () => {
  expect(resolveSectionKey('model')).toBe('api');
  expect(resolveSectionKey('sync')).toBe('sync');
  expect(resolveSectionKey('not-a-section')).toBeNull();
  expect(formatBuildInfoText(null)).toBe('');
  const info = { version:'0.5.5', web_patch_version:'0.5.5.1', build_id:'1234567890' };
  expect(formatBuildInfoText(info as Parameters<typeof formatBuildInfoText>[0])).toBe('v0.5.5.1 (热补丁) · 构建 未知时间 · 指纹 12345678');
});
