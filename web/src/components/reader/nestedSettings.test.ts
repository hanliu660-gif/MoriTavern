// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, nextTick, ref } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { CONNECTION_EXIT } from '../../composables/connectionExit';
import { guardConnectionExit } from '../../composables/useConnectionEdits';
import * as feedback from '../../composables/useFeedback';
import { settingsHarness } from './settingsHarness.test-helpers';
import ReaderSection from './ReaderSection.vue';

enableAutoUnmount(afterEach);
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
});
afterEach(() => { vi.restoreAllMocks(); document.body.replaceChildren(); });

async function nested() {
  const { store, items } = settingsHarness();
  const busy = ref(false);
  items.imageGen.run();
  const host = mount(ReaderSection, { props:{ items }, attachTo:document.body, global:{stubs:{
    ImageGenSection: {
      props:{show:Boolean}, data:()=>({text:''}),
      template:'<input v-show="show" id="fixture-art" v-model="text">',
    },
    ConnectionProfilesSection: {
      props:{show:Boolean},
      setup() {
        guardConnectionExit(ref(['备用连接']),busy);
        return {text:ref('')};
      },
      template:'<input v-show="show" id="fixture-connection" v-model="text">',
    },
  }}});
  await host.get('#fixture-art').setValue('保留生图提示词与尺寸');
  store.openSettingsAt('connections');
  await nextTick();
  await host.get('#fixture-connection').setValue('这次不保存的连接草稿');
  return {store,host,busy,back:()=>host.get('[aria-label="上一级"]').trigger('click')};
}
it('放弃嵌套连接修改后只退出连接，保留上一页生图编辑和焦点来源', async () => {
  const ask=vi.spyOn(feedback,'askConfirm').mockResolvedValue(true);
  const {host,store,back}=await nested();
  await back();
  await flushPromises();
  expect(ask).toHaveBeenCalledOnce();
  expect(store.settingsOpen).toBe(true);
  expect(host.get('[role=dialog]').attributes('data-section')).toBe('imageGen');
  expect((host.get('#fixture-art').element as HTMLInputElement).value).toBe('保留生图提示词与尺寸');
  expect(host.emitted('dismiss')).toBeUndefined();
  store.openSettingsAt('connections');
  await nextTick();
  expect((host.get('#fixture-connection').element as HTMLInputElement).value).toBe('');
});
it('保存中阻止返回，连续点击只确认一次，取消后连接草稿仍在', async () => {
  let decide!: (v:boolean)=>void;
  const ask=vi.spyOn(feedback,'askConfirm').mockImplementation(()=>new Promise(r=>{decide=r;}));
  const {host,busy,store,back}=await nested();
  busy.value=true;
  await back();
  expect(ask).not.toHaveBeenCalled();
  busy.value=false;
  await back();
  await back();
  expect(ask).toHaveBeenCalledOnce();
  decide(false);
  await flushPromises();
  expect(store.settingsOpen).toBe(true);
  expect(host.get('[role=dialog]').attributes('data-section')).toBe('connections');
  const dock = host.get('[data-tour-dock]').element;
  expect(dock.previousElementSibling?.classList.contains('sectionHead')).toBe(true);
  expect(dock.nextElementSibling?.classList.contains('modelTabs')).toBe(true);
  expect(dock.nextElementSibling?.nextElementSibling?.classList.contains('sectionBody')).toBe(true);
  expect(dock.closest('[role=dialog]')).toBe(host.get('[role=dialog]').element);
  expect((host.get('#fixture-connection').element as HTMLInputElement).value).toBe('这次不保存的连接草稿');
});


it('内层连接表单卸载时解除退出拦截，不影响后续分区', () => {
  const remove = vi.fn();
  const register = vi.fn(() => remove);
  const form = mount(defineComponent({
    setup() { guardConnectionExit(ref([]), ref(false)); return () => null; },
  }), { global: { provide: { [CONNECTION_EXIT]: register } } });
  expect(register).toHaveBeenCalledOnce();
  expect(remove).not.toHaveBeenCalled();
  form.unmount();
  expect(remove).toHaveBeenCalledOnce();
});
