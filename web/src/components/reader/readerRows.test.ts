// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defineComponent, h, isReactive, nextTick, reactive } from 'vue';
import type { UiMessage } from '../../sseReducer';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { useUserPersona } from '../../composables/useUserPersona';
import { fitDraft } from './frame';
import Volume from './Volume.vue';
import ReaderRows from './ReaderRows.vue';

type Report = (entries: Partial<IntersectionObserverEntry>[]) => void;
const cleanup: Array<() => void> = [];
afterEach(() => {
  for (const dispose of cleanup.splice(0)) dispose();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function reader(count = 512, editing = 0) {
  const reports: Report[] = [];
  const disconnect = vi.fn();
  vi.stubGlobal('IntersectionObserver', class {
    constructor(report: Report) { reports.push(report); }
    observe() {}
    unobserve() {}
    disconnect = disconnect;
  });
  const stream = document.createElement('section');
  document.body.append(stream);
  const reads = new Set<number>();
  const proxied = new Set<number>();
  const messages = reactive<UiMessage[]>(Array.from({ length: count }, (_, i) => ({
    get id() { reads.add(i + 1); if (isReactive(this)) proxied.add(i + 1); return i + 1; }, role: 'assistant', content: String(i + 1), extra: {},
  })));
  const rendered: number[] = [];
  const reflow = vi.fn();
  // 通过普通父组件传入消息，避免测试工具在 mount() 初始化 props 时递归枚举全部 getter。
  const view = mount(defineComponent({
    props: { editing: { type: Number, required: true }, session: { type: String, required: true },
      name: { type: String, required: true }, avatar: { type: String, required: true } },
    setup(props, { slots }) {
      return () => h(ReaderRows, {
        messages, stream, editing: props.editing, session: props.session, name: props.name, avatar: props.avatar,
        onReflow: reflow,
      }, slots);
    },
  }), {
    attachTo: stream,
    props: { editing, session: 'a', name: '', avatar: '' },
    slots: { default: ({ message, speaker }) => {
      rendered.push(message.id);
      if (message.id === editing) return h('textarea', { value: message.content });
      return h('span', { 'data-avatar': speaker.avatarUrl }, speaker.name + message.content);
    } },
  });
  cleanup.push(() => {
    if (view.exists()) view.unmount();
    stream.remove();
  });
  const row = (id: number) => stream.querySelector<HTMLElement>(`[data-kd-vm-id="n:${id}"]`)!;
  const report = async (target: Element, isIntersecting = true, callback = reports.at(-1)!) => {
    callback([{ target, isIntersecting, boundingClientRect: new DOMRect(0, 0, 200, 180) }]);
    await nextTick();
  };
  return { stream, view, messages, reads, proxied, rendered, reports, disconnect, row, report, reflow };
}

it('流式增量只更新当前行，署名和头像等共享属性变化仍刷新各行', async () => {
  const { messages, view, row, rendered } = reader();
  rendered.length = 0;
  messages[messages.length - 1].content += '…';
  await nextTick();
  expect(row(512).textContent).toBe('森屿512…');
  expect(rendered).toEqual([512]);
  await view.setProps({ name: '旅人', avatar: 'new-avatar' });
  expect(row(511).textContent).toBe('旅人511');
  expect(row(511).querySelector('span')?.dataset.avatar).toBe('new-avatar');
  messages[510].extra.speaker_name = '新署名';
  await nextTick();
  expect(row(511).textContent).toBe('新署名511');
});

it('长聊天以对数次测量找到首个部分可见行，只补偿视口上方的实际位移', async () => {
  const { stream, row, report } = reader();
  const initial = 255 * 180 + 22;
  Object.defineProperties(stream, {
    scrollHeight: { value: 512 * 180 }, clientHeight: { value: 600 },
    scrollTop: { value: initial, writable: true },
  });
  let measurements = 0;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this === stream) return new DOMRect(0, 40, 200, 600);
    measurements++;
    const id = Number(this.dataset.kdVmId?.slice(2));
    // 模拟上方消息中的图片加载增高；首个部分可见行自身增高不应带动阅读位置。
    const shift = (id > 250 && row(250).tagName === 'ARTICLE' ? 73 : 0)
      + (id > 256 && row(256).tagName === 'ARTICLE' ? 51 : 0);
    return new DOMRect(0, 40 + (id - 1) * 180 + shift - stream.scrollTop, 200, 180);
  });
  await report(row(250));
  expect(stream.scrollTop).toBe(initial + 73);
  expect(measurements).toBeLessThanOrEqual(Math.ceil(Math.log2(512)) + 2);
  measurements = 0;
  await report(row(250));
  expect(measurements).toBe(0);
  await report(row(270));
  expect(stream.scrollTop).toBe(initial + 73);
});

it('替换下来的占位元素不再改变可见性，异步增高后以真实行高回填', async () => {
  const { row, report, reflow } = reader(120);
  const old = row(12);
  await report(old);
  const active = row(12);
  expect(active.tagName).toBe('ARTICLE');
  await report(old, false);
  expect(row(12)).toBe(active);
  expect(reflow).toHaveBeenCalledTimes(1);
  Object.defineProperty(active, 'offsetHeight', { value: 417 });
  await report(active, false);
  expect(row(12).style.height).toBe('417px');
});

it('会话切换即使首尾和行数一致也重建邻域，旧回调与卸载前的异步补偿均不再生效', async () => {
  const { view, row, reports, report, reflow, disconnect } = reader(120);
  const oldReport = reports[0];
  await report(row(15));
  await view.setProps({ session: 'b' });
  await report(row(15), true, oldReport);
  expect(row(15).tagName).toBe('DIV');
  await report(row(32));
  expect(row(31).tagName).toBe('ARTICLE');
  reflow.mockClear();
  reports.at(-1)!([{ target: row(64), isIntersecting: true }]);
  view.unmount();
  await nextTick();
  expect(disconnect).toHaveBeenCalled();
  expect(reflow).not.toHaveBeenCalled();
});

it('短会话免观察，原地增删跨阈值和中间换序后仍按新下标显示邻域', async () => {
  const { messages, row, reports, report, disconnect } = reader(80);
  expect(reports).toHaveLength(0);
  messages.push({ id: 81, role: 'user', content: '', extra: {} });
  await nextTick();
  await report(row(15));
  expect(row(14).tagName).toBe('ARTICLE');
  [messages[14], messages[39]] = [messages[39], messages[14]];
  await nextTick();
  expect(row(14).tagName).toBe('DIV');
  expect(row(39).tagName).toBe('ARTICLE');
  const removed = messages[39];
  messages[39] = { id: 82, role: 'user', content: '', extra: {} };
  await nextTick();
  expect(row(39).tagName).toBe('DIV');
  messages[39] = removed;
  await nextTick();
  expect(row(15).tagName).toBe('DIV');
  messages.pop();
  await nextTick();
  expect(disconnect).toHaveBeenCalled();
  expect(row(14).tagName).toBe('ARTICLE');
});

it('局部滚动不遍历远端占位行，跨分段的相邻窗口互相覆盖，编辑框保留焦点', async () => {
  const { messages, reads, row, report } = reader(1024, 700);
  const editor = row(700).querySelector('textarea')!;
  editor.focus();
  editor.value = '未保存';
  reads.clear();
  await report(row(64));
  expect(row(56).tagName).toBe('ARTICLE');
  expect(row(72).tagName).toBe('ARTICLE');
  expect(reads.size).toBeLessThanOrEqual(160);
  await report(row(66));
  await report(row(64), false);
  expect(row(56).tagName).toBe('DIV');
  expect(row(64).tagName).toBe('ARTICLE');
  expect(row(74).tagName).toBe('ARTICLE');
  messages.push({ id: 1025, role: 'assistant', content: '', streaming: true, extra: {} });
  await nextTick();
  messages[messages.length - 1].content = '续写';
  await nextTick();
  expect(row(1025).textContent).toBe('森屿续写');
  expect(document.activeElement).toBe(editor);
  expect(editor.value).toBe('未保存');
});

it('键盘或旋转改变阅读区大小后每帧至多请求一次贴底，首帧、换会话和卸载不抢位置', async () => {
  const reports: Array<(width: number, height: number) => void> = [];
  const disconnect = vi.fn();
  const pending = new Map<number, FrameRequestCallback>();
  let nextId = 0;
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(fn => {
    pending.set(++nextId, fn);
    return nextId;
  });
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(id => { pending.delete(id); });
  const frame = () => {
    for (const [id, fn] of [...pending]) {
      pending.delete(id);
      fn(0);
    }
  };
  vi.stubGlobal('ResizeObserver', class implements ResizeObserver {
    constructor(private callback: ResizeObserverCallback) {}
    observe(target: Element) {
      reports.push((width, height) => this.callback([
        { target, contentRect: new DOMRect(0, 0, width, height), borderBoxSize: [], contentBoxSize: [], devicePixelContentBoxSize: [] },
      ], this));
    }
    unobserve = vi.fn();
    disconnect = disconnect;
  });
  // 短会话也可能有很长的末条消息，不能依赖虚拟化是否开启。
  const { view, reflow } = reader(36);
  expect(reports).toHaveLength(1);
  const resize = reports[0];
  resize(390, 537);
  resize(390, 537);
  frame();
  expect(reflow).not.toHaveBeenCalled();
  resize(390, 360);
  resize(390, 210);
  frame();
  expect(reflow).toHaveBeenCalledTimes(1);
  resize(844, 210);
  frame();
  expect(reflow).toHaveBeenCalledTimes(2);
  resize(390, 537);
  await view.setProps({ session: 'b' });
  resize(320, 440);
  reports.at(-1)!(390, 537);
  frame();
  expect(reflow).toHaveBeenCalledTimes(2);
  reports.at(-1)!(390, 320);
  view.unmount();
  frame();
  expect(reflow).toHaveBeenCalledTimes(2);
  expect(disconnect).toHaveBeenCalled();
});

it('阅读容器重排时允许四像素排版误差，用户上滑五像素或更多后不再吸底', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
  setActivePinia(createPinia());
  vi.spyOn(useAppStore(), 'loadPromptInject').mockResolvedValue();
  const host = document.createElement('div');
  const stage = document.createElement('div');
  stage.id = 'stage';
  document.body.append(host, stage);
  // 用当前文档承载传送内容，模拟 srcdoc 加载完成，保留真实滚动监听与重排回调。
  const view = mount(Volume, {
    attachTo: host, shallow: true, global: { stubs: { ReaderRows: false, teleport: false, Teleport: false } },
  });
  cleanup.push(() => { view.unmount(); host.remove(); stage.remove(); });
  const frame = view.get('iframe');
  Object.defineProperty(frame.element, 'contentDocument', { value: document });
  expect(view.emitted('frameReady')).toBeUndefined();
  await frame.trigger('load');
  expect(view.emitted('frameReady')).toHaveLength(1);
  expect(stage.querySelector('#chat .inputBox')).toBeTruthy();
  // 传送目标和依赖容器 ref 的行组件分两次挂载，等待两者均已就绪。
  const stream = await vi.waitFor(() => {
    const el = stage.querySelector<HTMLElement>('#stream');
    if (!el || !view.findComponent(ReaderRows).exists()) throw new Error('阅读区尚未挂载完成');
    return el;
  });
  let top = 0, height = 300;
  Object.defineProperties(stream, {
    scrollHeight: { value: 900 }, clientHeight: { get: () => height },
    scrollTop: { get: () => top, set: (value: number) => { top = Math.min(900 - height, value); } },
  });
  const rows = view.getComponent(ReaderRows);
  for (const gap of [0, 2, 4, 5, 20, 180]) {
    height = 300;
    stream.scrollTop = 600 - gap;
    stream.dispatchEvent(new Event('scroll'));
    height = 190;
    rows.vm.$emit('reflow');
    expect(stream.scrollTop).toBe(gap <= 4 ? 710 : 600 - gap);
  }
});

it('多行草稿测量期间保留输入框原高度，完成后释放最小高度并允许缩回单行', () => {
  const box = document.createElement('div');
  const draft = document.createElement('textarea');
  box.append(draft, document.createElement('span'), document.createElement('span'));
  document.body.append(box);
  cleanup.push(() => box.remove());
  box.style.minHeight = '38px';
  draft.style.height = '49px';
  const observed: string[] = [];
  Object.defineProperty(box, 'offsetHeight', { value: 120 });
  Object.defineProperties(draft, {
    getAnimations: { value: () => [] },
    scrollHeight: { get: () => {
      observed.push(box.style.minHeight);
      return draft.value.includes('\n') ? 47 : 24;
    } },
  });
  draft.value = '第一行\n继续编辑';
  fitDraft(draft, 'glass');
  expect(draft.style.height).toBe('49px');
  expect(box.style.minHeight).toBe('38px');
  draft.value = '单行';
  fitDraft(draft, 'glass');
  expect(draft.style.height).toBe('26px');
  expect(box.style.minHeight).toBe('38px');
  expect(observed).toEqual(['120px', '120px']);
});

it('超长历史远端按段占位，进入缓冲区才展开，离开时合并实测高度', async () => {
  const { stream, reports, report, row } = reader(4096);
  const blocks = stream.querySelectorAll<HTMLElement>('.readerBlock');
  expect(blocks.length).toBe(64);
  expect(stream.querySelectorAll('[data-kd-vm-id]').length).toBeLessThanOrEqual(128);
  const target = blocks[15];
  expect(target.style.height).toBe(64 * 180 + 'px');
  const [blockReport, rowReport] = reports;
  await report(target, true, blockReport);
  expect(row(975)).toBeTruthy();
  await report(row(975), true, rowReport);
  expect(row(975).tagName).toBe('ARTICLE');
  Object.defineProperty(row(975), 'offsetHeight', { value: 403 });
  await report(target, false, blockReport);
  expect(row(975).tagName).toBe('ARTICLE');
  await report(row(975), false, rowReport);
  expect(row(975)).toBeNull();
  expect(target.style.height).toBe(63 * 180 + 403 + 'px');
  await report(target, true, blockReport);
  expect(row(975).style.height).toBe('403px');
});

it('超长历史固定远端编辑行，换会话后拒绝旧整段通知并重置估算高度', async () => {
  const { stream, reports, report, messages, row, view } = reader(4096, 700);
  const oldReport = reports[0];
  const editor = row(700).querySelector('textarea')!;
  editor.focus();
  editor.value = '未保存的内容';
  messages.push({ id: 4097, content: '续写', role: 'assistant', extra: {} });
  await nextTick();
  expect(document.activeElement).toBe(editor);
  expect(row(700).querySelector('textarea')?.value).toBe('未保存的内容');
  const target = stream.querySelectorAll<HTMLElement>('.readerBlock')[2];
  messages[140] = { id: 8321, role: 'user', content: '短', extra: {} };
  await nextTick();
  expect(target.style.height).toBe(63 * 180 + 72 + 'px');
  await view.setProps({ session: '另一个会话', editing: 0 });
  await report(target, true, oldReport);
  expect(row(8321)).toBeNull();
  expect(row(700)).toBeNull();
});

it('画廊跳回阅读页时先挂载千行外的目标，只接受当前角色、会话和选择序号', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
  vi.stubGlobal('IntersectionObserver', class {
    observe() {}
    unobserve() {}
    disconnect() {}
  });
  setActivePinia(createPinia());
  const store = useAppStore();
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue();
  store.currentCharacterId = 'c';
  store.currentSessionId = 's';
  store.messages = Array.from({ length: 1400 }, (_, i) => ({
    id: i + 1, role: 'assistant' as const, content: String(i + 1), extra: {},
  }));
  const host = document.createElement('div');
  const stage = document.createElement('div');
  stage.id = 'stage';
  document.body.append(host, stage);
  const view = mount(Volume, {
    attachTo: host, shallow: true, global: { stubs: { ReaderRows: false, RowGroup: false, RowContent: false, teleport: false, Teleport: false } },
  });
  cleanup.push(() => { view.unmount(); host.remove(); stage.remove(); });
  const frame = view.get('iframe');
  Object.defineProperty(frame.element, 'contentDocument', { value: document });
  await frame.trigger('load');
  await vi.waitFor(() => expect(view.findComponent(ReaderRows).exists()).toBe(true));
  expect(stage.querySelector('article[data-kd-vm-id="n:1400"]')).toBeTruthy();
  const target = () => stage.querySelector('article[data-kd-vm-id="n:111"]');
  expect(target()).toBeNull();
  const seen: Element[] = [];
  vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(function(this: Element) { seen.push(this); });
  const detail = { characterId: 'c', sessionId: 's', messageId: 111, revision: store.chatRevision };
  const jump = async (patch: Partial<typeof detail>) => {
    window.dispatchEvent(new CustomEvent('kedai:jump-message-floor', { detail: { ...detail, ...patch } }));
    await nextTick();
    await nextTick();
  };
  for (const patch of [{ characterId: 'z' }, { sessionId: 'z' }, { revision: -1 }, { messageId: -1 }]) await jump(patch);
  expect(target()).toBeNull();
  await jump({});
  await vi.waitFor(() => expect(target()).toBeTruthy());
  expect(seen.includes(target()!)).toBe(true);
});

it('默认本人名只读一次，面具有独立名称时用我徽章标识作者', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
  setActivePinia(createPinia());
  const store = useAppStore();
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue();
  store.currentCharacterId = 'c';
  store.currentSessionId = 's';
  store.messages = [{ id: 1, role: 'user', content: '一封来信', extra: {} }];
  const { config } = useUserPersona();
  const initial = config.value;
  config.value = { enabled: false, name: '', description: '' };
  const host = document.createElement('div');
  const stage = document.createElement('div');
  stage.id = 'stage';
  document.body.append(host, stage);
  const view = mount(Volume, {
    attachTo: host, shallow: true, global: { stubs: {
      ReaderRows: false, Face: false, RowGroup: false, RowContent: false, teleport: false, Teleport: false,
    } },
  });
  cleanup.push(() => { view.unmount(); host.remove(); stage.remove(); config.value = initial; });
  const frame = view.get('iframe');
  Object.defineProperty(frame.element, 'contentDocument', { value: document });
  await frame.trigger('load');
  await vi.waitFor(() => expect(stage.querySelector('.mine .speaker b')?.textContent).toBe('我'));
  expect(stage.querySelector('.mine .speaker small')).toBeNull();
  config.value = {
    enabled: true, name: '', description: '', default_persona_id: 'guest',
    personas: [{ id: 'guest', name: '旅人', description: '' }],
  };
  await nextTick();
  expect(stage.querySelector('.mine .speaker b')?.textContent).toBe('旅人');
  expect(stage.querySelector('.mine .speaker small')?.textContent).toBe('我');
});

it('大历史只订阅近端行 ID，远端同长换序和替换仍能在入屏时准确定位', async () => {
  const { stream, messages, proxied, reports, report, row } = reader(4096);
  const first = proxied.size;
  const [groupReport, rowReport] = reports;
  [messages[973], messages[2074]] = [messages[2074], messages[973]];
  messages[975] = { id: 9120, role: 'assistant', content: '替换的消息', extra: {} };
  await nextTick();
  const block = stream.querySelectorAll('.readerBlock')[15];
  await report(block, true, groupReport);
  await report(row(2075), true, rowReport);
  expect(row(2075).tagName).toBe('ARTICLE');
  expect(row(9120).textContent).toContain('替换的消息');
  expect(row(974)).toBeNull();
  expect(first).toBeLessThanOrEqual(128);
  expect(proxied.size).toBeLessThanOrEqual(256);
});
