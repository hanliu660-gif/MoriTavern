// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { defineComponent, h, ref, withDirectives } from 'vue';
import { mount } from '@vue/test-utils';
import ScriptPanelIcon from '../ScriptPanelIcon.vue';
import Face from './Face.vue';
import Icon from './Icon.vue';
import Logo from './Logo.vue';
import Duskorbit from './Duskorbit.vue';
import SceneIcon from '../scene/SceneIcon.vue';
import ShelfList from './ShelfList.vue';
import { globalPresetId } from './readerPreset';
import { useReaderLayers } from './useReaderLayers';
import { vDialogue } from '../scene/dialogue';
import { vFitInlay } from '../scene/fitInlay';
import { edition } from '../scene/edition';
import { clockLabel, collapseLibrary, readerFolded, compactSidebar } from '../scene/reader';
import { useQuickReplyMode } from '../../composables/quickReplyMode';
import { loadQuickBarConfig } from '../../utils/quickBar';

it('历史会话每批 24 条，展开到末页后不再出现更多按钮', async () => {
  const list = mount(ShelfList, {
    props: { count: 49, label: '会话' },
    slots: { default: ({ limit }: { limit: number }) => h('span', String(limit)) },
  });
  expect(list.get('span').text()).toBe('24');
  await list.get('button').trigger('click');
  expect(list.get('span').text()).toBe('48');
  await list.get('button').trigger('click');
  expect(list.find('button').exists()).toBe(false);
  await list.setProps({ count: 0 });
  expect(list.text()).toBe('暂无会话');
});

it('关闭侧栏同时收起移动抽屉，缺失时间、插画映射和预设均有安全回退', () => {
  compactSidebar.value = true;
  collapseLibrary();
  expect([readerFolded.value, compactSidebar.value]).toEqual([true, false]);
  expect(clockLabel('无效时间')).toBe('');
  expect(clockLabel('2026-01-01T09:05:00')).toBe('09:05');
  expect(edition).toBeUndefined();
  expect(globalPresetId(null)).toBeNull();
  const cfg = loadQuickBarConfig({
    getItem: () => JSON.stringify({ items: [
      { id: 'old', kind: 'widget', label: '旧工具', visible: true, widgetId: 'w' },
      { id: 'keep', kind: 'prompt', label: '继续', payload: '继续', autoSend: false },
    ] }),
    setItem() {},
  });
  expect(cfg.items.map(item => item.id)).toEqual(['keep']);
});

it('快速回复默认只预览，同页入口同步开关，阅读抽屉保留返回位置', () => {
  localStorage.removeItem('kedai.quick-reply-auto-send.v1');
  const stack = ref<string[]>([]);
  let mode!: ReturnType<typeof useQuickReplyMode>;
  let peer!: ReturnType<typeof useQuickReplyMode>;
  let layers!: ReturnType<typeof useReaderLayers>;
  const app = mount({
    setup() {
      mode = useQuickReplyMode();
      peer = useQuickReplyMode();
      layers = useReaderLayers(ref<HTMLElement>(), stack);
      return () => h('div');
    },
  });
  expect(peer.quickAutoSend.value).toBe(false);
  mode.toggleQuickAutoSend();
  expect(peer.quickAutoSend.value).toBe(true);
  mode.toggleQuickAutoSend();
  layers.push('settings');
  expect(stack.value).toEqual(['settings']);
  app.unmount();
});

it('装饰图形不参与读屏，缺图时显示首字，脚本图标损坏后可切换新图', async () => {
  for (const shape of [Logo, Duskorbit]) {
    expect(mount(shape).get('svg').attributes('aria-hidden')).toBe('true');
  }
  for (const shape of [Icon, SceneIcon]) {
    const svg = mount(shape, { props: { name: 'close', size: 25 } }).get('svg');
    expect(svg.attributes('width')).toBe('25');
    expect(svg.attributes('aria-hidden')).toBe('true');
  }
  const face = mount(Face, { props: { name: '示例', size: 25 } });
  expect(face.text()).toBe('示');
  await face.setProps({ url: '/avatar.png' });
  expect(face.get('img').attributes('src')).toBe('/avatar.png');
  const icon = mount(ScriptPanelIcon, { props: { icon: 'data:image/png;base64,AA==' } });
  await icon.get('img').trigger('error');
  expect(icon.text()).toBe('◈');
  await icon.setProps({ icon: 'data:image/png;base64,AQ==' });
  expect(icon.find('img').exists()).toBe(true);
});

it('只突出独占一行的对白，多行输入时收起插画', async () => {
  const component = mount(defineComponent({
    props: { text: { type: String, default: '' } },
    setup(props) {
      return () => h('div', [
        withDirectives(h('article', [h('p', [h('q', '一句')]), h('p', ['引述', h('q', '两句')])]), [[vDialogue, true]]),
        h('textarea', { value: props.text }),
        withDirectives(h('span'), [[vFitInlay, [props.text, 'lodge']]]),
      ]);
    },
  }), { props: { text: '' } });
  expect(component.findAll('.sv-dialogue').map(q => q.text())).toEqual(['一句']);
  await component.setProps({ text: '甲\n乙' });
  expect(component.get('span').element.style.visibility).toBe('hidden');
  component.unmount();
});

it('阅读内页与外层分区共用前进和返回，整层关闭、跨侧栏和重复进入各走一次', async () => {
  const stack = ref<string[]>([]);
  const section = ref(false);
  let layers!: ReturnType<typeof useReaderLayers>;
  const app = mount({
    setup() {
      layers = useReaderLayers(ref<HTMLElement>(), stack, section);
      return () => h('div');
    },
  });
  const step = async (action: () => void, expected: string) => {
    action();
    await app.vm.$nextTick();
    expect(layers.turn.value).toBe(expected);
  };
  await step(() => layers.push('tools'), '');
  await step(() => layers.push('sessions'), 'step-next');
  await step(() => stack.value.pop(), 'step-prev');
  await step(() => { section.value = true; }, '');
  await step(() => { section.value = false; }, 'step-prev');
  await step(() => { section.value = true; }, '');
  await step(() => { section.value = false; stack.value = []; }, '');
  await step(() => layers.push('side'), '');
  await step(() => layers.push('settings'), 'from-side');
  await step(() => stack.value.pop(), 'return-side');
  app.unmount();
});

it('曾作为内嵌面板的独立模态框也阻止阅读层穿透', () => {
  const wrapper = document.createElement('div');
  wrapper.className = 'sv-hub-inline-panel';
  const dialog = document.createElement('section');
  dialog.setAttribute('aria-modal', 'true');
  const rect = new DOMRect(0, 0, 80, 80);
  dialog.getClientRects = () => Object.assign([rect], { item: (index: number) => index === 0 ? rect : null });
  wrapper.appendChild(dialog);
  document.body.appendChild(wrapper);
  let layers!: ReturnType<typeof useReaderLayers>;
  const view = mount({
    setup() {
      layers = useReaderLayers(ref<HTMLElement>(), ref<string[]>([]));
      return () => h('div');
    },
  });
  try {
    expect(layers.covered.value).toBe(true);
    expect(layers.obscured.value).toBe(true);
  } finally {
    view.unmount();
    wrapper.remove();
  }
});
