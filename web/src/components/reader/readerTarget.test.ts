// @vitest-environment happy-dom
import { createPinia, setActivePinia, storeToRefs } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { useChatTopbarController } from '../chat/useChatTopbarController';
import { useCharacterPresets } from '../../stores/characterPresets';
import { useAppStore } from '../../store';
import * as feedback from '../../composables/useFeedback';
import { useVolume } from './library';
import { openReaderTarget } from './readerTarget';
import type { Chat } from './menu';
import type { useChatInputController } from '../chat/useChatInputController';
import Library from './Library.vue';
import Pages from './Pages.vue';
import GreetingPickerModal from '../GreetingPickerModal.vue';

beforeEach(() => {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.characters = [{
    id: 'c', chara_name: '甲', name: '甲', file_path: '', avatar_path: null, first_mes: '开场',
    description: '', created_at: '',
  }];
  store.sessions = [{ id: 's', character_id: 'c', title: '主线', created_at: '', updated_at: '' }];
  store.currentCharacterId = 'c';
  store.currentSessionId = 's';
});

function drawer(page: string) {
  const store = useAppStore();
  return mount(Pages, { props: {
    page, book: useVolume(), nested: false, covered: false, editing: false, searchText: '',
    chat: { store, currentGreetings: storeToRefs(store).currentGreetings } as Chat,
    input: {} as ReturnType<typeof useChatInputController>, items: {},
  } });
}

it.each(['侧栏', '存档列表'])('%s 点当前失败存档会重试，加载成功后才关闭', async source => {
  const store = useAppStore();
  store.chatLoadFailure = 'history';
  const retry = vi.spyOn(store, 'retryDataLoad').mockResolvedValue(undefined);
  const panel = source === '侧栏' ? mount(Library, { props: { book: useVolume() } }) : drawer('sessions');
  try {
    await panel.get('.row.sess').trigger('click');
    await flushPromises();
    expect(retry).toHaveBeenCalledOnce();
    expect(panel.emitted('close')).toBeUndefined();
    retry.mockImplementationOnce(async () => { store.chatLoadFailure = null; });
    await panel.get('.row.sess').trigger('click');
    await flushPromises();
    expect(panel.emitted('close')).toHaveLength(1);
  } finally { panel.unmount(); }
});

it.each(['阅读器', '开场弹窗'])('%s 确认更换开场期间离开又返回同会话，旧确认作废', async source => {
  const store = useAppStore();
  const change = vi.spyOn(store, 'switchGreeting').mockResolvedValue(undefined);
  const confirm = vi.spyOn(feedback, 'askConfirm').mockImplementation(async () => {
    store.chatRevision += 2;
    return true;
  });
  const panel = source === '阅读器' ? drawer('greeting') : mount(GreetingPickerModal, { props: { mode: 'switch' } });
  try {
    await panel.get(source === '阅读器' ? '.row.option' : '.sv-greet-row').trigger('click');
    await flushPromises();
    expect(confirm).toHaveBeenCalledOnce();
    expect(change).not.toHaveBeenCalled();
  } finally {
    panel.unmount();
    confirm.mockRestore();
  }
});

it.each(['清空', '允许脚本', '改名'])('%s 确认框打开后目标变化，不能把旧确认施加到新选择', async action => {
  const store = useAppStore();
  vi.spyOn(useCharacterPresets(), 'refresh').mockResolvedValue(undefined);
  const clear = vi.spyOn(store, 'clearCurrentChat').mockResolvedValue(undefined);
  const grant = vi.spyOn(store, 'authorizeCurrentCharacterScripts').mockResolvedValue(undefined);
  const rename = vi.spyOn(store, 'renameSession').mockResolvedValue(null);
  store.messages = [{ id: 1, role: 'user', content: '仅用于测试', extra: {}, streaming: false }];
  const confirm = vi.spyOn(feedback, 'askConfirm').mockImplementation(async () => {
    if (action === '允许脚本') store.currentCharacterId = 'other';
    store.chatRevision += 2;
    return true;
  });
  const prompt = vi.spyOn(feedback, 'askPrompt').mockImplementation(async () => {
    store.chatRevision += 2;
    return '新名字';
  });
  let controller!: Chat;
  const panel = mount({ setup() {
    controller = useChatTopbarController();
    return () => null;
  } });
  try {
    if (action === '清空') await controller.onClearCurrentSession();
    if (action === '允许脚本') await controller.confirmScriptAuthorization();
    if (action === '改名') await controller.onRenameCurrentSession();
    expect(action === '改名' ? prompt : confirm).toHaveBeenCalledOnce();
    expect(clear).not.toHaveBeenCalled();
    expect(grant).not.toHaveBeenCalled();
    expect(rename).not.toHaveBeenCalled();
  } finally {
    confirm.mockRestore();
    prompt.mockRestore();
    panel.unmount();
  }
});

it('无效目标和生成中不切换，切换结果被新选择覆盖时保留页面', async () => {
  const store = useAppStore();
  const select = vi.spyOn(store, 'selectCharacter').mockImplementation(async () => {
    store.currentCharacterId = 'later';
  });
  expect(await openReaderTarget(store, '', true)).toBe(false);
  store.generating = true;
  expect(await openReaderTarget(store, 'other', true)).toBe(false);
  expect(select).not.toHaveBeenCalled();
  store.generating = false;
  expect(await openReaderTarget(store, 'other', true)).toBe(false);
  expect(store.currentCharacterId).toBe('later');
  expect(select).toHaveBeenCalledExactlyOnceWith('other');
});

it.each(['阅读器', '开场弹窗'])('%s 已有剧情或编辑过开场时，确认后保留原会话并用所选开场另建', async source => {
  for (const content of ['改过的开场', '已有剧情']) {
    const store = useAppStore();
    store.characters[0].alternate_greetings = ['新开场'];
    store.currentSessionId = 's';
    store.messages = [{ id: 1, role: 'assistant', content, extra: { first_mes: true } }];
    if (content === '已有剧情') store.messages.push({ id: 2, role: 'user', content: '正文', extra: {} });
    const original = JSON.stringify(store.messages);
    const change = vi.spyOn(store, 'switchGreeting').mockResolvedValue(undefined);
    const create = vi.spyOn(store, 'newSession').mockImplementation(async () => { store.currentSessionId = 'new'; });
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const panel = source === '阅读器' ? drawer('greeting') : mount(GreetingPickerModal, { props: { mode: 'switch' } });
    try {
      const row = panel.findAll(source === '阅读器' ? '.row.option' : '.sv-greet-row')[1];
      await row.trigger('click');
      await flushPromises();
      expect(confirm).toHaveBeenCalledOnce();
      expect(JSON.stringify(confirm.mock.calls[0])).toMatch(/保留.*新建/);
      expect(create).not.toHaveBeenCalled();
      expect(change).not.toHaveBeenCalled();
      expect(panel.emitted('close')).toBeUndefined();
      await row.trigger('click');
      await flushPromises();
      expect(create).toHaveBeenCalledWith(1);
      expect(change).not.toHaveBeenCalled();
      expect(JSON.stringify(store.messages)).toBe(original);
      expect(panel.emitted('close')).toHaveLength(1);
    } finally {
      panel.unmount();
      change.mockRestore();
      create.mockRestore();
      confirm.mockRestore();
    }
  }
});

it.each(['阅读器', '开场弹窗'])('%s 未改过开场可直接更换，确认后同条消息被编辑则作废', async source => {
  const store = useAppStore();
  store.messages = [{ id: 5, role: 'assistant', content: '开场', content_display: '展开文字', extra: { first_mes: true } }];
  const change = vi.spyOn(store, 'switchGreeting').mockResolvedValue(undefined);
  const create = vi.spyOn(store, 'newSession').mockResolvedValue(undefined);
  const confirm = vi.spyOn(feedback, 'askConfirm').mockImplementationOnce(async () => {
    store.messages[0].content = '编辑';
    return true;
  }).mockResolvedValueOnce(true);
  const panel = source === '阅读器' ? drawer('greeting') : mount(GreetingPickerModal, { props: { mode: 'switch' } });
  try {
    const row = panel.get(source === '阅读器' ? '.row.option' : '.sv-greet-row');
    await row.trigger('click');
    await flushPromises();
    expect(change).not.toHaveBeenCalled();
    expect(create).not.toHaveBeenCalled();
    expect(panel.emitted('close')).toBeUndefined();
    store.messages[0].content = '开场';
    await row.trigger('click');
    await flushPromises();
    expect(change).toHaveBeenCalledOnce();
    expect(create).not.toHaveBeenCalled();
    expect(panel.emitted('close')).toHaveLength(1);
  } finally {
    panel.unmount();
    confirm.mockRestore();
  }
});
