// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import * as api from '../api';
import { useAppStore } from '../store';
import CharacterHubModal from './character-hub/CharacterHubModal.vue';

vi.mock('../api/characterHub', () => ({
  getCharacterOverview: vi.fn(async () => ({ character_id: 'book', sessions: [], stats: {}, tags: [] })),
}));

beforeEach(() => {
  vi.restoreAllMocks();
  setActivePinia(createPinia());
});

async function setup() {
  const store = useAppStore();
  store.currentCharacterId = 'book';
  store.currentSessionId = 'first';
  store.openCharacterHub('book');
  store.characters = [{ id: 'book', name: '示例', chara_name: '示例' }] as typeof store.characters;
  vi.spyOn(store,'fetchCharacterDetail').mockResolvedValue(store.characters[0]);
  vi.spyOn(api, 'listAllSessions').mockResolvedValue([
    { id:'second', character_id:'book', title:'测试', created_at:'', updated_at:'', character_name:'示例', message_count:1 },
  ]);
  const panel = mount(CharacterHubModal);
  await flushPromises();
  await vi.waitFor(() => expect(panel.find('[data-scope="all"]').exists()).toBe(true), { timeout: 5000 });
  return { store, panel };
}

it('切换完成后自动返回，等待期间手动关闭无效', async () => {
  const { store, panel } = await setup();
  let finish!: () => void;
  vi.spyOn(store, 'switchSession').mockImplementation(() => new Promise<void>(resolve => { finish = resolve; }));
  await panel.get('[data-scope="all"]').trigger('click');
  await flushPromises();
  await panel.get('[type="search"]').setValue('示例');
  await panel.get('.kd-hub-sess-title-btn').trigger('click');
  await panel.get('.sv-modal-mask').trigger('click');
  expect(store.characterHubOpen).toBe(true);
  store.currentSessionId = 'second';
  finish();
  await flushPromises();
  expect(store.characterHubOpen).toBe(false);
  panel.unmount();
});

it('新建成功后退出档案，失败留下错误供重试', async () => {
  const { store, panel } = await setup();
  vi.spyOn(store,'newSession').mockRejectedValueOnce(new Error('测试失败')).mockImplementationOnce(async () => {
    store.currentSessionId = 'created';
  });
  const start = panel.get('[data-action="new"]');
  await start.trigger('click');
  await flushPromises();
  expect(store.characterHubOpen).toBe(true);
  expect(panel.find('.sv-feedback.err').exists()).toBe(true);
  await start.trigger('click');
  await flushPromises();
  expect(store.characterHubOpen).toBe(false);
  panel.unmount();
});

it('新建请求返回但没有切入新会话时，保留原档案和重试提示', async () => {
  const { store, panel } = await setup();
  try {
    vi.spyOn(store, 'newSession').mockResolvedValueOnce();
    await panel.get('[data-action="new"]').trigger('click');
    await flushPromises();
    expect(store.characterHubOpen).toBe(true);
    expect(store.currentSessionId).toBe('first');
    expect(panel.get('.sv-feedback.err').text()).toContain('未能打开新会话');
  } finally { panel.unmount(); }
});
