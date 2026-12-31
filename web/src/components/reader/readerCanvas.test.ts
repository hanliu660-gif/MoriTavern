// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { useAppStore } from '../../store';
import * as api from '../../api';
import { useImageGenStore } from '../../stores/imageGen';
import { activeScriptPanel, closeScriptPanel, openScriptPanel, resetGlobalTavernScriptsForTest, useGlobalTavernScripts } from '../../composables/useGlobalTavernScripts';
import { safeModeActive } from '../../composables/useSafeMode';
import Volume from './Volume.vue';

// 异步加载组件可在一次测试结束后才发出读取请求，整个文件都使用合成响应。
vi.hoisted(() => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
});

const cleanup: (() => void)[] = [];
function required<T>(node: T | null | undefined): T {
  if (!node) throw new Error('阅读器缺少目标节点');
  return node;
}
afterEach(() => {
  for (const dispose of cleanup.splice(0)) dispose();
  closeScriptPanel();
  resetGlobalTavernScriptsForTest();
  vi.restoreAllMocks();
});

async function setup(content = '第一行', html = false) {
  setActivePinia(createPinia());
  const store = useAppStore();
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue();
  store.characters = [{
    id: 'c', name: '甲', chara_name: '甲', description: '', avatar_path: null, file_path: '', created_at: '',
  }];
  store.currentCharacterId = 'c';
  store.currentSessionId = 's';
  store.sessions = [{ id: 's', character_id: 'c', title: '第一卷', created_at: '', updated_at: '' }];
  store.messages = [{ id: 1, role: 'assistant', content, extra: {} }];
  store.setRenderHtml(html);
  const host = document.createElement('div');
  const stage = document.createElement('div');
  stage.id = 'stage';
  document.body.append(host, stage);
  const frameWindow = mount(Volume, {
    attachTo: host, shallow: true, global: { stubs: {
      Pages: false, ChatWindow: false, RowGroup: false, ReaderScripts: false, AgentPanel: false, Events: false, Macros: false, DevToolsModal:false, MacrosModal:false, RenderPanelHost: false,
      ScriptPanelModal: { props: ['target'], template: '<div class="tested-panel">{{ target.name }}</div>' },
      teleport: false, Teleport: false,
    } },
  });
  cleanup.push(() => { frameWindow.unmount(); host.remove(); stage.remove(); });
  const frame = frameWindow.get('iframe');
  Object.defineProperty(frame.element, 'contentDocument', { value: document });
  await frame.trigger('load');
  await flushPromises();
  const stream = required(stage.querySelector<HTMLElement>('#stream'));
  vi.spyOn(stream, 'getBoundingClientRect').mockReturnValue(new DOMRect(226, 90, 640, 425));
  window.dispatchEvent(new Event('resize'));
  const click = async (selector: string) => {
    const button = stage.querySelector<HTMLButtonElement>(selector);
    expect(button, selector).toBeTruthy();
    required(button).click();
    await nextTick();
    await flushPromises();
  };
  const canvas = () => host.querySelector<HTMLElement>('.reader-canvas');
  const wait = () => vi.waitFor(() => expect(canvas()).toBeTruthy(), { timeout: 5000 });
  return { store, host, stage, click, canvas, wait };
}

it('纯文本不提供多余模式，前端卡跟随 HTML 开关，输入框与草稿保持，抽屉阻止穿透', async () => {
  const { store, stage, click, canvas, wait } = await setup('纯文字', true);
  expect(canvas()).toBeNull();
  expect(stage.querySelector('.cardTools')).toBeNull();
  const draft = required(stage.querySelector<HTMLTextAreaElement>('#draft'));
  draft.value = '未发出的正文';
  draft.dispatchEvent(new Event('input'));
  await click('[aria-label="更多会话操作"]');
  expect(stage.querySelector('[data-entry="interactive"]')).toBeNull();
  await click('.drawer [aria-label="关闭"]');
  store.messages.push({ id: 2, role: 'assistant', content: '<body>剧情卡</body>', extra: {} });
  await wait();
  expect(stage.querySelector('.cardTools')).toBeNull();
  expect(canvas()?.style.left).toBe('226px');
  expect(canvas()?.hasAttribute('inert')).toBe(false);
  expect(canvas()?.querySelector('.sv-chat-host')).toBeTruthy();
  expect(canvas()?.querySelector('.sv-inputbar,.sv-topbar')).toBeNull();
  await click('[aria-label="酒馆工具箱"]');
  expect(canvas()?.hasAttribute('inert')).toBe(true);
  expect(canvas()?.classList.contains('concealed')).toBe(true);
  await click('.drawer [aria-label="关闭"]');
  expect(canvas()?.hasAttribute('inert')).toBe(false);
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  expect(canvas()).toBeNull();
  expect(stage.querySelector('#draft')).toBe(draft);
  expect(draft.value).toBe('未发出的正文');
});

it('整页卡遵守 HTML 选择，关闭后不自动跳回，开启 HTML 不等于授权', async () => {
  const { store, stage, click, canvas, wait } = await setup('<html><body>角色卡</body></html>');
  expect(canvas()).toBeNull();
  const grant = vi.spyOn(store, 'authorizeCurrentCharacterScripts');
  expect(stage.querySelector('.cardTools')?.textContent).toContain('开启 HTML');
  await click('.cardTools button');
  await wait();
  expect(store.renderHtml).toBe(true);
  expect(grant).not.toHaveBeenCalled();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  expect(store.renderHtml).toBe(false);
  store.messages.push({ id: 2, role: 'assistant', content: '<body>后续</body>', extra: {} });
  await nextTick();
  expect(canvas()).toBeNull();
});

it('普通卡开启 HTML 不切换正文，不提示脚本，空会话也不多出操作条', async () => {
  const { store, stage, click, canvas } = await setup();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  expect(store.renderHtml).toBe(true);
  expect(canvas()).toBeNull();
  expect(stage.querySelector('.cardTools')).toBeNull();
  store.messages = [];
  await nextTick();
  expect(canvas()).toBeNull();
  expect(stage.querySelector('.cardTools')).toBeNull();
});

it('静态状态栏直接显示，脚本才询问授权，关闭 HTML 后只留正文', async () => {
  const { store, stage, canvas, wait } = await setup('海面平静。\n<details><summary>航线</summary>港口</details>', true);
  await wait();
  expect(stage.querySelector('.cardTools')).toBeNull();
  expect(store.currentScriptAuthorized).toBe(false);
  store.messages[0].content = '<html><body><button onclick="void 0">灯</button></body></html>';
  await nextTick();
  expect(stage.querySelector('.cardTools')?.textContent).toContain('授权角色卡 JS');
  store.setRenderHtml(false);
  await nextTick();
  expect(canvas()).toBeNull();
  expect(store.currentScriptAuthorized).toBe(false);
});

it('重新打开中途出现前端卡的会话，末条是普通消息也能显示并单独授权，清空后退出卡片', async () => {
  const { store, stage, canvas, wait } = await setup('开场', true);
  store.messages = [
    { id: 1, role: 'assistant', content: '开场', extra: {} },
    { id: 2, role: 'assistant', content: '<body><button onclick="void 0">选择</button></body>', extra: {} },
    { id: 3, role: 'user', content: '继续', extra: {} },
  ];
  await nextTick();
  expect(stage.querySelector('.cardTools')?.textContent).toContain('授权角色卡 JS');
  await wait();
  expect(store.currentScriptAuthorized).toBe(false);
  store.messages = [];
  await nextTick();
  expect(canvas()).toBeNull();
  expect(stage.querySelector('.cardTools')).toBeNull();
});

it('已开启的整页卡直接进入互动，切换到普通角色时还原阅读', async () => {
  const { store, canvas, wait } = await setup('<html><body>角色卡</body></html>', true);
  await wait();
  store.messages = [];
  store.currentCharacterId = 'new';
  store.currentSessionId = 'other';
  await nextTick();
  expect(canvas()).toBeNull();
});

it('从全局脚本管理直接打开面板，旧角色请求在切换后清空，未授权角色脚本不会打开', async () => {
  const { store, host, wait } = await setup();
  const panel = { id: 'one', name: '合成面板', content: '/* fixture */', buttons: [] };
  expect(safeModeActive.value).toBe(false);
  openScriptPanel({ ...panel, scope: 'character' });
  expect(activeScriptPanel.value).toBeNull();
  openScriptPanel({ ...panel, scope: 'global' });
  await wait();
  await vi.waitFor(() => expect(host.querySelector('.tested-panel')?.textContent).toBe('合成面板'));
  store.chatRevision++;
  await nextTick();
  expect(activeScriptPanel.value).toBeNull();
  expect(host.querySelector('.tested-panel')).toBeNull();
});

it('回复完成时跨视图只触发一次生图，切换视图本身不触发', async () => {
  const { store, click, wait } = await setup('<body>第一行</body>');
  const complete = vi.spyOn(useImageGenStore(), 'handleAssistantReplyCompleted').mockResolvedValue(undefined);
  store.generating = true;
  await nextTick();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  await wait();
  expect(complete).not.toHaveBeenCalled();
  store.generating = false;
  await nextTick();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  expect(complete).toHaveBeenCalledTimes(1);
  expect(complete).toHaveBeenCalledWith('s', 1, '<body>第一行</body>', 0);
});

it('会话中途出现的整页卡在用户回复时仍可操作，切换到同角色普通会话后回阅读', async () => {
  const { store, canvas, wait } = await setup('序章', true);
  store.messages.push({ id: 2, role: 'assistant', content: '<html><body>后续卡</body></html>', extra: {} });
  await wait();
  const previous = canvas();
  store.messages.push({ id: 3, role: 'user', content: '继续', extra: {} });
  await nextTick();
  expect(canvas() === previous).toBe(true);
  store.currentSessionId = 'other';
  store.messages = [{ id: 4, role: 'assistant', content: '另一卷', extra: {} }];
  await nextTick();
  expect(canvas()).toBeNull();
});

it('从酒馆工具箱进入脚本面板，关闭抽屉后只打开目标全局脚本', async () => {
  const { globalScriptTree, globalScriptsLoaded } = useGlobalTavernScripts();
  globalScriptTree.value = [{
    id: 'one', name: '合成全局脚本', type: 'script', content: '/* fixture */', enabled: true,
    button: { enabled: true, buttons: [{ name: '操作', visible: true }] },
  }];
  globalScriptsLoaded.value = true;
  const { stage, host, click, wait } = await setup();
  await click('[aria-label="酒馆工具箱"]');
  await click('.drawer [data-entry="scriptPanel"]');
  await vi.waitFor(() => expect(stage.querySelector('.page-scriptPanel .row.option')?.textContent).toContain('合成全局脚本'));
  await click('.page-scriptPanel .row.option');
  await wait();
  await vi.waitFor(() => expect(host.querySelector('.tested-panel')?.textContent).toBe('合成全局脚本'));
  expect(activeScriptPanel.value?.scope).toBe('global');
  expect(stage.querySelector('.drawer')).toBeNull();
});

it('互动视图读取下一卷和历史失败时都有可见的阅读列，重试恢复后重新挂载画布', async () => {
  const { store, stage, canvas, wait } = await setup('<html><body>角色卡</body></html>', true);
  await wait();
  store.loadingHistory = true;
  await nextTick();
  expect(canvas()).toBeNull();
  expect(stage.querySelector('#stream .column') !== null).toBe(true);
  expect(stage.querySelector('#stream')?.hasAttribute('inert')).toBe(false);
  store.chatLoadFailure = 'history';
  store.loadingHistory = false;
  await nextTick();
  expect(canvas()).toBeNull();
  expect(stage.querySelector('#stream .column') !== null).toBe(true);
  store.chatLoadFailure = null;
  await nextTick();
  await wait();
});

function requestDecision(store: ReturnType<typeof useAppStore>, runId = 'run', sid = 's') {
  const name = 'memory_write';
  store.onSseEvent({ type: 'tool_call', name, input: {}, call_id: runId });
  store.onSseEvent({ type: 'tool_authorization_required', name, risk: 'sensitive',
    reason: '写入记忆', run_id: runId, call_id: runId, session_id: sid });
}

it('普通阅读不挂载生成诊断，首次手动查看才载入，再次打开沿用原面板', async () => {
  const { store, host } = await setup();
  const panel = () => host.querySelector('.sv-agent-panel');
  expect(panel()).toBeNull();
  store.openAgentPanel();
  await vi.waitFor(() => expect(panel()?.querySelector('[data-check=agent]')).toBeTruthy(), { timeout: 5000 });
  const first = panel();
  store.collapseAgentPanel();
  await nextTick();
  expect(host.querySelector<HTMLElement>('.reader-trace')?.style.display).toBe('none');
  store.openAgentPanel();
  await nextTick();
  expect(panel()).toBe(first);
});

it('从菜单进入问题排查时同页查看事件与宏，返回后仍在原菜单', async () => {
  const {host, stage, click} = await setup();
  await click('[aria-label="酒馆工具箱"]');
  await click('.drawer [data-entry="diagnostics"]');
  await vi.waitFor(() => expect(host.querySelector('[data-check=events]')).toBeTruthy(), { timeout: 5000 });
  const pane = required(host.querySelector<HTMLElement>('.reader-trace'));
  expect(pane.getAttribute('aria-modal')).toBe('true');
  for (const tab of ['events','macros']) {
    required(pane.querySelector<HTMLButtonElement>('[data-check='+tab+']')).click();
    await vi.waitFor(() => expect(pane.querySelector('.diagnostic-detail')?.textContent).toContain(tab === 'events' ? '回复中断' : '占位符'), {timeout:3000});
    expect(pane.querySelectorAll('[role=dialog]')).toHaveLength(0);
  }
  required(pane.querySelector<HTMLButtonElement>('[aria-label=上一级]')).click();
  await nextTick();
  expect(pane.style.display).toBe('none');
  expect(stage.querySelector('.page-tools')).toBeTruthy();
});

it('用户收起诊断后，新授权自动出现。收起后可从正文进入，同一回执不重复提交', async () => {
  const resolve = vi.spyOn(api, 'resolveToolAuthorization').mockResolvedValue(undefined);
  const { store, host, stage } = await setup();
  const visible = () => host.querySelector<HTMLElement>('.reader-trace')?.style.display !== 'none' &&
    !!host.querySelector('.reader-trace .sv-agent-panel.open');
  const close = async () => {
    required(host.querySelector<HTMLButtonElement>('[data-reader-trace-close]')).click();
    await nextTick();
  };
  store.collapseAgentPanel();
  store.callTraceOpen = true;
  requestDecision(store);
  await vi.waitFor(() => expect(visible()).toBe(true), { timeout: 5000 });
  expect(visible()).toBe(true);
  expect(store.callTraceOpen).toBe(false);
  await close();
  store.onSseEvent({ type: 'token', text: '后续' });
  await nextTick();
  expect(visible()).toBe(false);
  const link = required(stage.querySelector<HTMLButtonElement>('.composer .tip .linky'));
  expect(link.textContent).toBe('查看请求并决定');
  link.click();
  await nextTick();
  expect(visible()).toBe(true);
  const action = required(Array.from(host.querySelectorAll<HTMLButtonElement>('.tool-auth-btns button'))
    .find(b => b.textContent === '仅允许本次'));
  action.click();
  action.click();
  await flushPromises();
  expect(resolve).toHaveBeenCalledTimes(1);
  expect(resolve).toHaveBeenCalledWith('memory_write', 'once', 's', 'run', 'run');
  expect(stage.querySelector('.composer .tip .linky')).toBeNull();
  await close();
  store.openAgentPanel();
  await nextTick();
  expect(visible()).toBe(true);
  expect(host.querySelector('.tool-auth-btns button')).toBeNull();
  await close();
  requestDecision(store, 'second');
  await flushPromises();
  expect(visible()).toBe(true);
  expect(host.querySelectorAll('.tool-auth-btns button')).toHaveLength(2);
});

it('手机的授权等待保留上层表单，退出后面板出现并阻止输入穿透，收起后还原', async () => {
  const match = window.matchMedia.bind(window);
  vi.spyOn(window, 'matchMedia').mockImplementation(query => {
    const list = match(query);
    if (query === '(max-width: 767px)') Object.defineProperty(list, 'matches', { value: true });
    return list;
  });
  const { store, host, stage, click } = await setup();
  await click('[aria-label="酒馆工具箱"]');
  requestDecision(store);
  await flushPromises();
  expect(stage.querySelector('.drawer') !== null).toBe(true);
  expect(host.querySelector('.reader-trace[aria-modal=true]')).toBeNull();
  await click('.drawer [aria-label="关闭"]');
  expect(host.querySelector('.reader-trace.readerSectionMask[aria-modal=true]')).not.toBeNull();
  expect(host.querySelector('.mori-volume')?.hasAttribute('inert')).toBe(true);
  await vi.waitFor(() => expect(host.querySelector('[data-reader-trace-close]')).toBeTruthy(), { timeout: 5000 });
  required(host.querySelector<HTMLButtonElement>('[data-reader-trace-close]')).click();
  await nextTick();
  expect(host.querySelector('.mori-volume')?.hasAttribute('inert')).toBe(false);
});

it('无正则的脚本整页卡开启 HTML 后仍需独立授权，可单独收起提示', async () => {
  const { stage, store, click, wait } = await setup('<html><body>笔记<script>void 0</script></body></html>');
  await click('.cardTools button');
  await wait();
  expect(store.currentScriptAuthorized).toBe(false);
  expect(stage.querySelector('.cardTools')?.textContent).toContain('查看并授权角色卡 JS');
  await click('[aria-label="关闭脚本提示"]');
  expect(stage.querySelector('.cardTools')).toBeNull();
  expect(store.currentScriptAuthorized).toBe(false);
  store.currentCharacterId = 'other';
  await nextTick();
  expect(store.currentScriptAuthorized).toBe(false);
});

it('长会话读到末尾后首次进入互动，画布仍需停在最新消息处', async () => {
  const { store, click, canvas, wait } = await setup();
  store.messages = Array.from({ length: 128 }, (_, i) => ({
    id: i+1, role: 'assistant' as const, content: i === 0 ? '<body>开场</body>' : '第'+(i+1)+'行', extra: {},
  }));
  await nextTick();
  const height = 31000;
  const viewport = 520;
  const proto = HTMLElement.prototype;
  const props = ['scrollHeight','clientHeight','scrollTop'] as const;
  const originals = props.map(key=>Object.getOwnPropertyDescriptor(proto,key));
  const tops = new WeakMap<HTMLElement, number>();
  const isCanvas = (el: HTMLElement) => el.classList.contains('sv-canvas');
  cleanup.push(() => {
    props.forEach((key,i)=>{
      const original=originals[i];
      if(original) Object.defineProperty(proto,key,original);
      else Reflect.deleteProperty(proto,key);
    });
  });
  Object.defineProperties(proto,{
    scrollHeight: { configurable:true, get(this: HTMLElement){return isCanvas(this)?height:0;} },
    clientHeight: { configurable:true, get(this: HTMLElement){return isCanvas(this)?viewport:0;} },
    scrollTop: {
      configurable:true, get(this: HTMLElement){return tops.get(this)??0;},
      set(this: HTMLElement,value: number){tops.set(this,Math.max(0,Math.min(height-viewport,value)));},
    },
  });
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  await wait();
  await vi.waitFor(()=>expect(canvas()?.querySelector('.sv-canvas')).toBeTruthy(),{timeout:5000});
  const area=required(canvas()?.querySelector<HTMLElement>('.sv-canvas'));
  await vi.waitFor(()=>expect(area.scrollTop).toBe(height-viewport),{timeout:1000});
  // 用户随后上滑并插入新的回复时，不允许原地强制跳回底部。
  area.scrollTop=1000;
  area.dispatchEvent(new Event('scroll'));
  store.messages.push({id:129, role:'assistant', content:'新行', extra:{}});
  await nextTick();
  await flushPromises();
  expect(area.scrollTop).toBe(1000);
});


it('4096 条互动会话按段收起远端占位，进入中段仍能按实际楼层恢复邻近消息', async () => {
  const observers: { targets:Set<Element>; report:IntersectionObserverCallback }[] = [];
  const previous = globalThis.IntersectionObserver;
  vi.stubGlobal('IntersectionObserver', class {
    targets = new Set<Element>();
    constructor(public report: IntersectionObserverCallback) { observers.push(this); }
    observe(el: Element){ this.targets.add(el); }
    unobserve(el: Element){ this.targets.delete(el); }
    disconnect(){ this.targets.clear(); }
  });
  cleanup.push(() => vi.stubGlobal('IntersectionObserver', previous));
  const { store, click, canvas, wait } = await setup();
  const depthReads = new Set<number>();
  store.messages = Array.from({ length: 4096 }, (_, i) => ({
    id: i + 1, role: 'assistant' as const, content: i === 0 ? '<body>开场</body>' : '第' + (i + 1) + '行',
    extra: { get hidden() { depthReads.add(i); return false; } },
  }));
  await nextTick();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  await wait();
  const host = required(canvas()?.querySelector<HTMLElement>('.sv-chat-host'));
  await vi.waitFor(() => expect(host.querySelectorAll('[data-kd-vm-id]').length).toBeGreaterThan(0));
  expect(depthReads.size).toBeGreaterThan(0);
  expect.soft(depthReads.size).toBeLessThanOrEqual(128);
  expect(host.querySelectorAll('[data-kd-vm-id]').length).toBeLessThanOrEqual(128);
  const blocks=host.querySelectorAll<HTMLElement>('.sv-history-block');
  expect(blocks).toHaveLength(64);
  const block=blocks[15];
  expect(block.style.height).toBe((180 + 28) * 64 + 'px');
  async function enter(target: Element) {
    const observer=required(observers.find(o=>o.targets.has(target)));
    const entry={target,isIntersecting:true,boundingClientRect:new DOMRect(0,0,200,180)};
    observer.report([entry as IntersectionObserverEntry], new IntersectionObserver(()=>{}));
    await nextTick();
  }
  await enter(block);
  await enter(required(host.querySelector('[data-kd-vm-id="n:975"]')));
  expect(host.querySelector('[data-kd-vm-id="n:975"]')).toBeNull();
  expect(block.querySelectorAll('chat-message-item-stub').length).toBeGreaterThan(0);
  expect(depthReads.has(976)).toBe(true);
  expect(host.querySelectorAll('.sv-history-block')).toHaveLength(64);
});

it('缺少可见性观察器时互动会话仍保留全部历史，不留下无入口的假占位', async () => {
  const previous = globalThis.IntersectionObserver;
  vi.stubGlobal('IntersectionObserver', undefined);
  cleanup.push(() => vi.stubGlobal('IntersectionObserver', previous));
  const { store, click, canvas, wait } = await setup();
  store.messages = Array.from({ length: 96 }, (_, i) => ({
    id: i + 1, role: 'assistant' as const, content: i === 0 ? '<body>开场</body>' : '第' + (i + 1) + '行', extra: {},
  }));
  await nextTick();
  await click('[aria-label="更多会话操作"]');
  await click('.drawer [data-entry="html"]');
  await wait();
  const host=required(canvas()?.querySelector<HTMLElement>('.sv-chat-host'));
  expect(host.querySelectorAll('chat-message-item-stub')).toHaveLength(96);
});
