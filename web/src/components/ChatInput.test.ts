// @vitest-environment happy-dom
// 使用现役阅读输入框，检查回复档位、发送、快速回复与附件生命周期。
import { paletteId } from '../theme';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { activeComposer, mountReaderForTest } from './reader/readerHarness.test-helpers';
import { createPinia, setActivePinia } from 'pinia';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

// 带会话的输入框会按需挂载群聊条，本测试只验证输入和草稿。
vi.mock('../api/phase4', () => ({
  getSessionGroupChat: vi.fn(async () => ({ group: null, members: [] })),
}));

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    listModels: vi.fn().mockResolvedValue([]),
    listSlashCommands: vi.fn().mockResolvedValue([]),
    listQuickReplies: vi.fn().mockResolvedValue([]),
  };
});

import { useAppStore } from '../store';
import { isImage, MODES } from './chat/useChatInputController';
async function mountInput() {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.characters = ['c1', 'a'].map(id => ({
    id, name: id, chara_name: id, description: '', file_path: '', avatar_path: null, created_at: '',
  }));
  return mountReaderForTest();
}

beforeEach(() => {
    paletteId.value = 'dusk'; memStorage.clear(); });

describe('阅读器输入框 组件(阶段 A 补测)', () => {
  it('插画主题内的参数、附件和发送入口共用真实输入框', async () => {
    paletteId.value = 'celadon-matte';
    const { wrapper } = await mountInput();
    expect(wrapper.get('.composeBottom .send').text()).toBe('发送');
    expect(wrapper.findAll('textarea')).toHaveLength(1);
    expect(wrapper.find('[aria-label="添加附件"]').exists()).toBe(true);
    await wrapper.get('[aria-label="生成参数"]').trigger('click');
    expect(wrapper.get('.readerSection[data-section=api]').text()).toContain('思考强度');
    wrapper.unmount();
  });

  it('挂载渲染输入栏与发送按钮', async () => {
    const { wrapper } = await mountInput();
    expect(wrapper.find('.composer').exists()).toBe(true);
    expect(wrapper.find('.composeBottom .send').exists()).toBe(true);
    expect(wrapper.find('.inputBox').exists()).toBe(true);
  });

  it('模式按钮点击走 setAgentMode action(不由组件直改 state)', async () => {
    const { store, wrapper } = await mountInput();
    const setSpy = vi.spyOn(store, 'setAgentMode');
    await wrapper.get('[aria-label="生成参数"]').trigger('click');
    const modeButtons = wrapper.findAll('[aria-label="生成模式"] button');
    expect(modeButtons).toHaveLength(3);

    await modeButtons[2].trigger('click');
    expect(setSpy).toHaveBeenCalled();
    // store 值同步更新(证明走的是真实 action 而非空壳)
    expect(store.agentMode).toBe('agent');
  });

  it('生成中切换为「停止」按钮,不再显示发送(防重复提交)', async () => {
    const { store, wrapper } = await mountInput();
    // 未生成:发送按钮在场、停止按钮不在
    expect(wrapper.find('.composeBottom .send').exists()).toBe(true);
    expect(wrapper.find('.composeBottom .send.stop').exists()).toBe(false);

    store.generating = true;
    await wrapper.vm.$nextTick();
    // 生成中:替换为停止按钮
    expect(wrapper.find('.composeBottom .send.stop').exists()).toBe(true);
    expect(wrapper.find('.composeBottom .send').attributes('title')).toBe('停止生成');
  });

  it('无角色或无输入时发送按钮禁用', async () => {
    const { wrapper } = await mountInput();
    // 初始无 currentCharacterId 且无输入 → 禁用
    expect(wrapper.find('.composeBottom .send').attributes('disabled')).toBeDefined();
  });

  it('停止中:停止按钮禁用并标注「正在停止」(SENDFIX-2 过渡态)', async () => {
    const { store, wrapper } = await mountInput();
    store.generating = true;
    await wrapper.vm.$nextTick();
    store.stopping = true;
    await wrapper.vm.$nextTick();

    const btn = wrapper.find('.composeBottom .send.stop');
    expect(btn.exists()).toBe(true);
    expect(btn.attributes('disabled')).toBeDefined();
    expect(btn.attributes('title')).toBe('正在停止…');
  });
});

describe('阅读器输入框 发送失败草稿保留(SENDFIX-2)', () => {
  it('未被受理(409/网络等)时原文留在输入框,不清空', async () => {
    const { store, wrapper } = await mountInput();
    store.currentCharacterId = 'c1';
    const sendSpy = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: false });

    await wrapper.find('textarea').setValue('这条会被拒');
    await wrapper.find('.composeBottom .send').trigger('click');
    await vi.waitFor(() => expect(sendSpy).toHaveBeenCalled());
    await wrapper.vm.$nextTick();

    expect((wrapper.find('textarea').element as HTMLTextAreaElement).value, '发送失败必须保留原文').toBe('这条会被拒');
    wrapper.unmount();
    setActivePinia(createPinia());
    expect(useComposerDraftsStore().chatDraft('c1', null).text).toBe('这条会被拒');
  });

  it.each(['快捷栏', '快速回复'])('%s 直发只提交快捷内容，草稿与附件仍在', async (entry) => {
    const { store, wrapper } = await mountInput();
    store.currentCharacterId = 'c1';
    const sendSpy = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
    await wrapper.find('textarea').setValue('未完成的草稿');
    const draft = useComposerDraftsStore().chatDraft('c1', store.currentSessionId);
    const file = new File(['附件内容'], 'note.txt', { type: 'text/plain' });
    draft.attachments.push(file);
    const vm = await activeComposer(wrapper);
    if (entry === '快捷栏') vm.onQuickBarPrompt('快捷内容', true);
    else {
      vm.toggleQuickAutoSend();
      vm.fillQuickReply({ id: 1, name: '答复', label: '答复', content: '快捷内容', enabled: true, position: 0, sort_order: 0 });
    }
    await vi.waitFor(() => expect(sendSpy).toHaveBeenCalledTimes(1));
    expect(sendSpy.mock.calls[0][0]).toBe('快捷内容');
    expect(sendSpy.mock.calls[0][1] ?? []).toEqual([]);
    expect(draft.text).toBe('未完成的草稿');
    expect(draft.attachments).toEqual([file]);
    wrapper.unmount();
  });

  it('受理成功后清空输入框(正常路径不受影响)', async () => {
    const { store, wrapper } = await mountInput();
    store.currentCharacterId = 'c1';
    const sendSpy = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });

    await wrapper.find('textarea').setValue('正常发送');
    await wrapper.find('.composeBottom .send').trigger('click');
    await vi.waitFor(() => expect(sendSpy).toHaveBeenCalled());
    await vi.waitFor(() => expect((wrapper.find('textarea').element as HTMLTextAreaElement).value).toBe(''));
  });
});

describe('自定义模型选择器与分段滑块指示器', () => {
  it('自定义模型入口打开模型与连接，分段指示器使用真实绑定', async () => {
    const { store, wrapper } = await mountInput();
    const settings = vi.spyOn(store, 'openSettingsAt').mockImplementation(() => {});
    await wrapper.get('[aria-label="切换模型"]').trigger('click');
    expect(settings).toHaveBeenCalledWith('connections');
    expect(wrapper.find('select.sv-model-select').exists()).toBe(false);
    await wrapper.get('[aria-label="生成参数"]').trigger('click');
    expect(settings).toHaveBeenLastCalledWith('api');
  });
});

describe('阅读器输入框 图像附件(视觉能力包 D2)', () => {
  it('图片只留 [图片: 名称] 标记且不拼 base64;载荷走 attachments;预览 URL 每附件一次且用完回收', async () => {
    const createUrl = vi.fn(() => 'blob:mock-1');
    const revokeUrl = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', { value: createUrl, writable: true, configurable: true });
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeUrl, writable: true, configurable: true });

    const { store, wrapper } = await mountInput();
    store.currentCharacterId = 'c1';
    const sendSpy = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });

    const file = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], '图标.png', { type: 'image/png' });
    const fileInput = wrapper.find('input[type="file"]');
    Object.defineProperty(fileInput.element, 'files', { value: [file], configurable: true });
    await fileInput.trigger('change');
    await wrapper.vm.$nextTick();

    expect(wrapper.text()).toContain('重新添加');
    // 预览条:同一附件在模板中两次取值仍只创建一次对象 URL(修复双倍泄漏)
    expect(wrapper.find('.readerFiles img').exists()).toBe(true);
    expect(createUrl).toHaveBeenCalledTimes(1);

    await wrapper.find('textarea').setValue('看这张图');
    await wrapper.find('.composeBottom .send').trigger('click');
    // FileReader 异步读取:等待提交
    await vi.waitFor(() => expect(sendSpy).toHaveBeenCalled());

    const [content, payload] = sendSpy.mock.calls[0] as [
      string,
      Array<{ name: string; mime: string; data_url: string }>,
    ];
    expect(content).toContain('看这张图');
    expect(content).toContain('[图片: 图标.png]');
    expect(content).not.toContain('base64');
    expect(payload).toHaveLength(1);
    expect(payload[0].name).toBe('图标.png');
    expect(payload[0].mime).toBe('image/png');
    expect(payload[0].data_url.startsWith('data:image/png;base64,')).toBe(true);
    // 发送后回收预览 URL(不再泄漏);清空/回收发生在受理结果返回之后(SENDFIX-2),故等它落定
    await vi.waitFor(() => expect(revokeUrl).toHaveBeenCalledWith('blob:mock-1'));
  });

  it('移除附件后回收其预览 URL,且不再渲染该预览(FE-2 验收)', async () => {
    const createUrl = vi.fn(() => 'blob:mock-rm');
    const revokeUrl = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', { value: createUrl, writable: true, configurable: true });
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeUrl, writable: true, configurable: true });

    const { wrapper } = await mountInput();
    const file = new File([new Uint8Array([1, 2, 3])], '待移除.png', { type: 'image/png' });
    const fileInput = wrapper.find('input[type="file"]');
    Object.defineProperty(fileInput.element, 'files', { value: [file], configurable: true });
    await fileInput.trigger('change');
    await wrapper.vm.$nextTick();
    expect(wrapper.find('.readerFiles img').exists()).toBe(true);
    expect(createUrl).toHaveBeenCalledTimes(1);

    await wrapper.find('.readerFiles button').trigger('click');

    expect(revokeUrl).toHaveBeenCalledWith('blob:mock-rm');
    expect(wrapper.find('.readerFiles').exists()).toBe(false);
  });

  it('组件卸载时回收未发送附件的预览 URL(FE-2 验收)', async () => {
    const createUrl = vi.fn(() => 'blob:mock-unmount');
    const revokeUrl = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', { value: createUrl, writable: true, configurable: true });
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeUrl, writable: true, configurable: true });

    const { wrapper } = await mountInput();
    const file = new File([new Uint8Array([9])], '未发送.png', { type: 'image/png' });
    const fileInput = wrapper.find('input[type="file"]');
    Object.defineProperty(fileInput.element, 'files', { value: [file], configurable: true });
    await fileInput.trigger('change');
    await wrapper.vm.$nextTick();
    expect(createUrl).toHaveBeenCalledTimes(1);
    expect(revokeUrl).not.toHaveBeenCalled();

    wrapper.unmount();

    expect(revokeUrl).toHaveBeenCalledWith('blob:mock-unmount');
  });

  it('useChatInputController 导出的模式常量与图片判定 helper 保持一致', () => {
    expect(MODES.map((m) => m.label)).toEqual(['直接回复', '润色回复', '酒馆工具']);
    expect(MODES.map((m) => m.key)).toEqual(['fast', 'deep', 'agent']);
    expect(isImage(new File(['x'], 'a.png', { type: 'image/png' }))).toBe(true);
    expect(isImage(new File(['x'], 'a.txt', { type: 'text/plain' }))).toBe(false);
  });
});

it('历史恢复中回车和快捷直发都不能发送，草稿保留且恢复后首次回车生效', async () => {
  const {store,wrapper} = await mountInput();
  store.currentCharacterId = 'c1';
  store.loadingHistory = true;
  const send = vi.spyOn(store,'sendMessage').mockResolvedValue({ accepted:true });
  const field = wrapper.get('textarea');
  await field.setValue('测试草稿');
  await field.trigger('keydown',{key:'Enter'});
  (await activeComposer(wrapper)).onQuickBarPrompt('快捷内容',true);
  expect(send).not.toHaveBeenCalled();
  expect((field.element as HTMLTextAreaElement).value).toBe('测试草稿');
  store.loadingHistory = false;
  await field.trigger('keydown',{key:'Enter'});
  expect(send).toHaveBeenCalledTimes(1);
  wrapper.unmount();
});

it('恢复失败时发送按钮、回车与快捷直发均禁用，重试成功后可以提交原稿', async () => {
  const { store, wrapper } = await mountInput();
  try {
    store.currentCharacterId = 'a';
    store.currentSessionId = 's';
    store.chatLoadFailure = 'history';
    const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
    const field = wrapper.get('textarea');
    await field.setValue('保留草稿');
    expect(wrapper.get('.composeBottom .send').attributes('disabled')).toBeDefined();
    await field.trigger('keydown', { key: 'Enter' });
    (await activeComposer(wrapper)).onQuickBarPrompt('直接发', true);
    expect(send).not.toHaveBeenCalled();
    expect((field.element as HTMLTextAreaElement).value).toBe('保留草稿');
    store.chatLoadFailure = null;
    await field.trigger('keydown', { key: 'Enter' });
    expect(send).toHaveBeenCalledTimes(1);
  } finally { wrapper.unmount(); }
});

it('附件读取中途切走又返回同一会话，旧请求不发出且附件仍在原草稿', async () => {
  const { store, wrapper } = await mountInput();
  let complete!: () => void;
  const read = vi.spyOn(FileReader.prototype, 'readAsText').mockImplementation(function (this: FileReader) {
    complete = () => this.onload?.call(this, new ProgressEvent('load') as ProgressEvent<FileReader>);
  });
  try {
    store.currentCharacterId = 'a';
    store.currentSessionId = 's';
    const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
    const drafts = useComposerDraftsStore();
    const source = drafts.chatDraft('a', 's');
    const file = new File(['text'], 'a.txt');
    drafts.setChatAttachments(source, [file]);
    await wrapper.get('textarea').setValue('保留附件');
    await wrapper.get('.composeBottom .send').trigger('click');
    expect(read).toHaveBeenCalled();
    store.chatRevision += 2;
    complete();
    await vi.waitFor(() => expect(source.sending).toBe(false));
    expect(send).not.toHaveBeenCalled();
    expect(source.text).toBe('保留附件');
    expect(source.attachments).toEqual([file]);
  } finally {
    read.mockRestore();
    wrapper.unmount();
  }
});
