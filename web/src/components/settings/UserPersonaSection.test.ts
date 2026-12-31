// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import * as api from '../../api';
import * as feedback from '../../composables/useFeedback';
import UserPersonaSection from './UserPersonaSection.vue';

const original = {
  enabled: true, name: '甲', description: '保留', default_persona_id: 'a',
  personas: [{ id:'a', name:'甲', description:'保留' }, { id:'b', name:'乙', description:'留在这里' }],
  character_bindings: { c1:'b', c2:'a' },
};
async function render() {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.currentCharacterId = 'c1';
  store.settingsOpen = true;
  vi.spyOn(api, 'getUserPersona').mockResolvedValue(original);
  const save = vi.spyOn(api, 'saveUserPersona').mockImplementation(async c => c);
  const bind = vi.spyOn(api, 'setUserPersonaBinding').mockResolvedValue(original);
  const view = mount(UserPersonaSection);
  await flushPromises();
  return { view, save, bind, store };
}
afterEach(() => vi.restoreAllMocks());
it('优先展示角色专属面具，改变绑定保留编辑与其他角色，只在点保存时提交', async () => {
  const {view,save,bind} = await render();
  expect(view.get<HTMLInputElement>('#persona-name').element.value).toBe('乙');
  await view.get('#persona-name').setValue('编辑乙');
  await view.get('#persona-binding').setValue('');
  expect(bind).not.toHaveBeenCalled();
  expect(save).not.toHaveBeenCalled();
  await view.get('[data-save-mask]').trigger('click');
  expect(save).toHaveBeenCalledWith(expect.objectContaining({
    character_bindings: { c2:'a' }, name:'甲',
    personas: [expect.objectContaining({ name:'甲' }),expect.objectContaining({ name:'编辑乙' })],
  }));
  view.unmount();
});
it('取消删除保留原面具，保存失败可以重试，放弃之前拦截关闭', async () => {
  const {view,save,store} = await render();
  const confirm = vi.spyOn(feedback,'askConfirm').mockResolvedValue(false);
  await view.get('[data-remove-mask]').trigger('click');
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(view.findAll('[data-mask-id]')).toHaveLength(2);
  await view.get('#persona-name').setValue('改名');
  save.mockRejectedValueOnce(new Error('未写入'));
  await view.get('[data-save-mask]').trigger('click');
  await flushPromises();
  expect(view.text()).toContain('保存失败');
  expect(store.requestSettingsClose()).toBe(false);
  await flushPromises();
  await view.get('[data-save-mask]').trigger('click');
  await flushPromises();
  expect(save).toHaveBeenCalledTimes(2);
  expect(store.requestSettingsClose()).toBe(true);
  view.unmount();
});
