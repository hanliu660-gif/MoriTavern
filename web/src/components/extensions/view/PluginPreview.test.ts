// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import { listQuickBarRuntimeActions } from '../../../utils/quickBar';
import type { UiPresentation } from '../../../extensions/contract';
import PluginContent from './PluginContent.vue';
import PluginPreview from './PluginPreview.vue';

const image = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=';
function fixture(): UiPresentation {
  const palette = {
    background: '#ecddee', surface: '#ffffff', text: '#102030', accent: '#245467',
    button: '#146245', buttonText: '#f0ffff', image: 'assets/paper.png',
  };
  return {
    id: 'mori.demo', name: '试读', assets: { 'assets/paper.png': image },
    view: {
      panels: [{ id: 'book', title: '随笔', text: '正文\n<strong>原样显示</strong>', image: 'assets/paper.png',
        buttons: [{ id: 'mark', label: '记一笔' }] }],
      buttons: [{ id: 'save', label: '收藏' }], shortcuts: [{ id: 'save', label: '收藏' }, { id: 'leaf', label: '翻页' }],
      theme: { light: palette, dark: { ...palette, background: '#1a2233' }, font: 'serif', radius: 8 },
    },
  };
}

it('预览包含面板与去重后的操作，仅向父层传动作，不注册快捷栏或全局外观', async () => {
  const before = document.documentElement.style.cssText;
  const shortcuts = listQuickBarRuntimeActions();
  const wrapper = mount(PluginPreview, { props: { item: fixture() } });
  try {
    expect(wrapper.text()).toContain('<strong>原样显示</strong>');
    expect(wrapper.find('strong').exists()).toBe(false);
    expect(wrapper.get('img').attributes('src')).toBe(image);
    const actions = wrapper.findAll('[data-mori-action]');
    expect(actions.map(b => b.text())).toEqual(['记一笔', '收藏', '翻页']);
    for (const button of actions) await button.trigger('click');
    expect(wrapper.emitted('action')).toEqual([['mark'], ['save'], ['leaf']]);
    const page = wrapper.get('[data-mori-sample]');
    expect(page.attributes('style')).toContain('#ecddee');
    await wrapper.get('[data-mori-preview-toggle]').trigger('click');
    expect(page.attributes('style')).toContain('#1a2233');
    expect(document.documentElement.style.cssText).toBe(before);
    expect(listQuickBarRuntimeActions()).toEqual(shortcuts);
  } finally { wrapper.unmount(); }
});

it('工作台显式模拟亮暗时不重复展示切换，允许父层即时更新', async () => {
  const wrapper = mount(PluginPreview, { props: { item: fixture(), dark: false } });
  expect(wrapper.find('[data-mori-preview-toggle]').exists()).toBe(false);
  expect(wrapper.get('[data-mori-sample]').attributes('style')).toContain('#ecddee');
  await wrapper.setProps({ dark: true });
  expect(wrapper.get('[data-mori-sample]').attributes('style')).toContain('#1a2233');
  wrapper.unmount();
});

it('不加载未核对图片，不把数据当作 HTML、字体或 CSS 解析', () => {
  const item = fixture();
  const theme = item.view.theme;
  if (!theme) throw new Error('测试缺少主题');
  theme.light.accent = 'url(https://invalid.test)';
  theme.radius = 999;
  Object.assign(theme, { font: 'url(invalid)' });
  item.assets['assets/paper.png'] = 'data:image/svg+xml;base64,PHN2Zz4=';
  item.view.panels[0].text = '<img src="https://invalid.test">';
  const wrapper = mount(PluginPreview, { props: { item } });
  expect(wrapper.find('img').exists()).toBe(false);
  expect(wrapper.findAll('[style]').some(el => /invalid|999px|svg\+xml/.test(el.attributes('style') || ''))).toBe(false);
  expect(wrapper.text()).toContain('<img');
  wrapper.unmount();
});

it('无界面时有明确说明且不出现模拟操作', () => {
  const wrapper = mount(PluginPreview, { props: { item: { ...fixture(), view: { panels: [], buttons: [], shortcuts: [] } } } });
  expect(wrapper.text()).toContain('未声明');
  expect(wrapper.find('button').exists()).toBe(false);
  wrapper.unmount();
});


it('只含面板的工作台预览仍能模拟亮暗，并隔离宿主的已安装底纹与按钮配色', async () => {
  const item = fixture();
  delete item.view.theme;
  const wrapper = mount(PluginPreview, { props: { item, dark: true } });
  try {
    const page = wrapper.get('[data-mori-sample]');
    const night = page.attributes('style') ?? '';
    expect(night).toContain('--mp-image: none');
    expect(night).toContain('--mp-button-text:');
    await wrapper.setProps({ dark: false });
    expect(page.attributes('style')).not.toBe(night);
  } finally { wrapper.unmount(); }
});


it('实际面板切换到单独询问时不重复显示全局按钮，标题、正文和按钮均作纯文本', async () => {
  const item = fixture();
  const wrapper = mount(PluginContent, { props: { item } });
  try {
    expect(wrapper.get('h3').text()).toBe('随笔');
    const btn = { id: 'choose', label: '<b>选择</b>' };
    await wrapper.setProps({ dialog: {
      id: 'ask', title: '摘录', text: '<em>保留哪一句？</em>', image: 'assets/paper.png', buttons: [btn, btn],
    } });
    expect(wrapper.find('h3').exists()).toBe(false);
    expect(wrapper.get('img').attributes('alt')).toBe('摘录');
    expect(wrapper.get('p').text()).toContain('<em>');
    expect(wrapper.findAll('button')).toHaveLength(1);
    expect(wrapper.get('button').text()).toBe(btn.label);
    expect(wrapper.find('em, b').exists()).toBe(false);
    await wrapper.get('button').trigger('click');
    expect(wrapper.emitted('action')).toEqual([['choose']]);
  } finally { wrapper.unmount(); }
});
