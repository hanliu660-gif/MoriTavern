// @vitest-environment happy-dom
import { flushPromises } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import * as api from '../../api';
import type { SlashExecResult } from '../../utils/tavernRuntimeTypes';
import { useAppStore } from '../../store';
import type { ImageGenConfig } from '../../api/imageGen';
import { useImageGenStore } from '../../stores/imageGen';
import { useComposerDraftsStore } from '../../stores/composerDrafts';
import { activeComposer, mountReaderForTest } from './readerHarness.test-helpers';

const commands = ['echo','event-emit','setvar','getvar','help','img','len'].map(name => ({
  name, description: '命令说明 ' + name, params: name === 'help' ? '' : '<内容>',
}));
vi.mock('../../api', async original => ({
  ...await original<typeof import('../../api')>(),
  listSlashCommands: vi.fn(),
  executeSessionSlash: vi.fn(),
  listQuickReplies: vi.fn().mockResolvedValue([]),
}));

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  vi.mocked(api.listSlashCommands).mockReset().mockResolvedValue(commands);
  vi.mocked(api.executeSessionSlash).mockReset().mockResolvedValue({ ok: true, pipe: '3', outputs: ['清晨'] });
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

async function setup() {
  const store = useAppStore();
  store.characters = [{ id: 'c', name: '甲', chara_name: '甲', description: '', file_path: '', avatar_path: null, created_at: '' }];
  store.currentCharacterId = 'c';
  store.currentSessionId = 's';
  store.messages = [{ id: 7, role: 'assistant', content: '你好', extra: {} }];
  const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
  const images = useImageGenStore();
  const generate = vi.spyOn(images, 'generateFromSlash').mockResolvedValue(true);
  const { wrapper } = await mountReaderForTest();
  images.config = { enabled: true } as ImageGenConfig;
  const area = wrapper.get<HTMLTextAreaElement>('#draft');
  const draft = () => area.element.value;
  const click = async () => { await wrapper.get('.composeBottom .send').trigger('click'); await flushPromises(); };
  return { store, wrapper, area, draft, click, send, generate, slash: vi.mocked(api.executeSessionSlash) };
}
function deferred<T>() {
  let finish: ((result: T) => void) | undefined;
  const promise = new Promise<T>(resolve => { finish = resolve; });
  return { promise, resolve: (result: T) => finish?.(result) };
}

it('只对输入框明确键入的已知命令请求当前会话，纯文字显示回执并允许关闭', async () => {
  const { wrapper, area, click, draft, send, slash } = await setup();
  await area.setValue('  /echo 清晨 | /len ');
  await click();
  expect(slash).toHaveBeenCalledExactlyOnceWith('s','/echo 清晨 | /len');
  expect(send).not.toHaveBeenCalled();
  expect(draft()).toBe('');
  expect(wrapper.get('.slashReply').text()).toContain('清晨');
  expect(wrapper.get('.slashReply').text()).toContain('3');
  await wrapper.get('[aria-label="关闭命令结果"]').trigger('click');
  expect(wrapper.find('.slashReply').exists()).toBe(false);
});

it('正文中的斜杠与双斜杠转义不执行命令，未知或授权桥专用命令不作为聊天发送', async () => {
  const { area, click, draft, send, slash, generate } = await setup();
  for (const value of ['普通 /echo 叙述','//img 湖面','//setvar key=a b']) {
    await area.setValue(value);
    await click();
    expect(send).toHaveBeenLastCalledWith(value.startsWith('//') ? value.slice(1) : value, []);
  }
  for (const value of ['/send 继续','/不存在','/wrong']) {
    await area.setValue(value);
    await click();
    expect(draft()).toBe(value);
  }
  expect(slash).not.toHaveBeenCalled();
  expect(generate).not.toHaveBeenCalled();
  expect(send).toHaveBeenCalledTimes(3);
});

it('命令搭配附件、空会话、缺失生图提示时均保留原输入，不进入普通聊天', async () => {
  const { store, area, click, draft, send, slash, generate } = await setup();
  await area.setValue('/img');
  await click();
  expect(draft()).toBe('/img');
  const drafts = useComposerDraftsStore();
  const current = drafts.chatDraft('c','s');
  const attachment = new File(['内容'], '故事.txt');
  drafts.setChatAttachments(current, [attachment]);
  await area.setValue('/img 湖面');
  await click();
  expect(current.attachments).toEqual([attachment]);
  expect(draft()).toBe('/img 湖面');
  store.currentSessionId = null;
  await flushPromises();
  await area.setValue('/setvar key=a b');
  await click();
  expect(draft()).toBe('/setvar key=a b');
  expect(send).not.toHaveBeenCalled();
  expect(slash).not.toHaveBeenCalled();
  expect(generate).not.toHaveBeenCalled();
});

it('生成画面取消或失败留原稿，等待中不重复生图，成功不清掉新输入', async () => {
  const { area, click, draft, generate, send } = await setup();
  generate.mockResolvedValueOnce(false);
  await area.setValue('/img 湖面');
  await click();
  expect(generate).toHaveBeenCalledWith(expect.objectContaining({ sessionId:'s', targetMessageId:7, prompt:'湖面' }));
  expect(draft()).toBe('/img 湖面');
  const next = deferred<boolean>();
  generate.mockReturnValueOnce(next.promise);
  await click();
  await click();
  expect(generate).toHaveBeenCalledTimes(2);
  await area.setValue('后续草稿');
  next.resolve(true);
  await flushPromises();
  expect(draft()).toBe('后续草稿');
  expect(send).not.toHaveBeenCalled();
});

it('快捷按钮直发生图保留原稿和附件，快捷按钮和卡片回填都不自动执行变量命令', async () => {
  const { wrapper, area, draft, generate, click, send, slash } = await setup();
  const input = await activeComposer(wrapper);
  const drafts = useComposerDraftsStore();
  const current = drafts.chatDraft('c','s');
  const file = new File(['内容'], '附件.txt');
  drafts.setChatAttachments(current, [file]);
  await area.setValue('原有草稿');
  input.onQuickBarPrompt('/img 雨天', true);
  await flushPromises();
  expect(generate).toHaveBeenCalledOnce();
  expect(draft()).toBe('原有草稿');
  expect(current.attachments).toEqual([file]);
  input.onQuickBarPrompt('/setvar key=day 3', true);
  await flushPromises();
  expect(draft()).toBe('原有草稿');
  drafts.setChatAttachments(current, []);
  await area.setValue('');
  input.onQuickBarPrompt('/setvar key=day 3', true);
  await flushPromises();
  expect(draft()).toBe('/setvar key=day 3');
  drafts.fillCardText(current, '/setvar key=day 4');
  await flushPromises();
  await click();
  expect(draft()).toBe('/setvar key=day 4');
  expect(slash).not.toHaveBeenCalled();
  expect(send).not.toHaveBeenCalled();
});

it('失效、失败和迟到回执不丢草稿，不向切换后的会话展示结果', async () => {
  const { store, wrapper, area, draft, click, send, slash } = await setup();
  slash.mockResolvedValueOnce({ ok:false, error:'无效命令', outputs: [], pipe:'' });
  await area.setValue('/echo 等待');
  await click();
  expect(draft()).toBe('/echo 等待');
  expect(wrapper.get('[role=alert]').text()).toContain('命令');
  const task = deferred<SlashExecResult>();
  slash.mockReturnValueOnce(task.promise);
  await click();
  await click();
  expect(slash).toHaveBeenCalledTimes(2);
  store.currentSessionId = 't';
  await flushPromises();
  await area.setValue('新草稿');
  task.resolve({ ok: true, outputs: ['不串线'], pipe:'' });
  await flushPromises();
  expect(wrapper.text()).not.toContain('不串线');
  expect(draft()).toBe('新草稿');
  store.currentSessionId = 's';
  await flushPromises();
  expect(draft()).toBe('/echo 等待');
  expect(send).not.toHaveBeenCalled();
});

it('只在命令位置联想，未结束的输入法回车、Shift+Enter 与旧会话均不能误补全', async () => {
  const { wrapper, store, area, draft, send, slash } = await setup();
  await area.setValue('在故事里 /ec');
  expect(wrapper.find('.slashList').exists()).toBe(false);
  await area.setValue('/');
  expect(wrapper.findAll('.slashList button').length).toBeGreaterThan(1);
  await area.setValue('/ec');
  await area.trigger('keydown', { key:'Enter', isComposing:true });
  await area.trigger('keydown', { key:'Enter', shiftKey:true });
  expect(draft()).toBe('/ec');
  expect(wrapper.get('.slashList').text()).toContain('命令说明');
  await area.trigger('keydown', { key:'Enter' });
  expect(draft()).toBe('/echo ');
  await area.setValue('/eve');
  store.currentSessionId = 't';
  await flushPromises();
  expect(wrapper.find('.slashList').exists()).toBe(false);
  expect(send).not.toHaveBeenCalled();
  expect(slash).not.toHaveBeenCalled();
});
