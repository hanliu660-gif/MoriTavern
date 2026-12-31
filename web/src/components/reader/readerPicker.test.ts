// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { mountReaderForTest } from './readerHarness.test-helpers';

const platform = vi.hoisted(() => ({ android: false }));
vi.mock('../../platform', async importOriginal => ({
  ...await importOriginal<typeof import('../../platform')>(),
  get isAndroid() { return platform.android; },
}));

afterEach(() => {
  platform.android = false;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each([true, false])('Android=%s 角色导入可选择 CHARX 和带角色信息的图片，并交由同一解析器判定', async android => {
  platform.android = android;
  setActivePinia(createPinia());
  const { wrapper, store } = await mountReaderForTest();
  const input = wrapper.get('input[type=file]:not([multiple])');
  expect(input.attributes('accept')).toBe(android ? undefined : '.png,.json,.charx,.jpg,.jpeg,.webp');
  const upload = vi.spyOn(store, 'uploadCharacter').mockRejectedValue(new Error('无法解析'));
  const file = new File(['?'], '示例.charx');
  Object.defineProperty(input.element, 'files', { value: [file] });
  await input.trigger('change');
  await flushPromises();
  expect(upload).toHaveBeenCalledWith(file);
  await input.trigger('change');
  await flushPromises();
  expect(upload).toHaveBeenCalledTimes(2);
});

const builtin = {
  id: 'builtin-system', name: '助手', chara_name: '助手', description: '', created_at: '', avatar_path: null, file_path: '',
};
const role = { ...builtin, id: 'spring', name: '系统助手', chara_name: '系统助手' };
it('空库和内置角色提供直接导入，同名用户卡与加载失效时隐藏', async () => {
  setActivePinia(createPinia());
  const { wrapper, store } = await mountReaderForTest();
  const show = () => wrapper.find('.firstCard').exists();
  expect(show()).toBe(true);
  store.characters = [builtin];
  store.currentCharacterId = builtin.id;
  await flushPromises();
  expect(show()).toBe(true);
  expect(wrapper.get('.firstCard').text()).toContain('导入角色卡');
  store.characters = [role];
  store.currentCharacterId = role.id;
  await flushPromises();
  expect(show()).toBe(false);
  store.characters = [builtin];
  store.currentCharacterId = builtin.id;
  store.loadingHistory = true;
  await flushPromises();
  expect(show()).toBe(false);
});

it('首次导入失败可用同一文件重试，不会重入。成功后焦点回到阅读框', async () => {
  setActivePinia(createPinia());
  const { wrapper, store } = await mountReaderForTest();
  store.characters = [builtin];
  store.currentCharacterId = builtin.id;
  await flushPromises();
  const input = wrapper.get<HTMLInputElement>('input[type=file]:not([multiple])');
  const open = vi.spyOn(input.element, 'click');
  await wrapper.get('.firstCard .primary').trigger('click');
  expect(open).toHaveBeenCalledOnce();
  const file = new File(['{}'], '样例.json');
  Object.defineProperty(input.element, 'files', { value: [file] });
  let release: (()=>void) | undefined;
  const deferred = new Promise<void>(resolve => { release = resolve; });
  const upload = vi.spyOn(store, 'uploadCharacter').mockRejectedValueOnce(new Error('读取失败')).mockImplementation(async () => {
    await deferred;
    store.characters = [builtin, role];
    store.currentCharacterId = role.id;
    return role;
  });
  await input.trigger('change');
  await flushPromises();
  expect(wrapper.get('.firstCard [role=alert]').text()).toContain('重试');
  await input.trigger('change');
  await input.trigger('change');
  expect(upload).toHaveBeenCalledTimes(2);
  expect(wrapper.get('.firstCard .primary').attributes('disabled')).toBeDefined();
  release?.();
  await flushPromises();
  expect(wrapper.find('.firstCard').exists()).toBe(false);
  expect(document.activeElement).toBe(wrapper.get('#draft').element);
});
