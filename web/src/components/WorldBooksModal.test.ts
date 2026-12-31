// @vitest-environment happy-dom
// WorldBooksModal 组件测试(M5 补测):654 行组件,此前无任何测试。
// 覆盖:弹窗装载渲染、空列表时的「暂无独立世界书」空态、加载失败时的错误提示、
// 以及关闭动作置 worldBooksOpen=false(该字段为纯 UI 开关,无配套 action,
// 见 tools/check-arch.mjs 的 UI_FLAG_WHITELIST);条目表单的扫描窗口编辑面(WB-D:
// 插入深度与 scan_depth 分栏、留空不提交该键)。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { ref } from 'vue';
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

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    listWorldBooks: vi.fn().mockResolvedValue([]),
    getWorldBookEntries: vi.fn().mockResolvedValue([]),
    getCharacterWorldEntries: vi.fn().mockResolvedValue([]),
    saveCharacterWorldEntries: vi.fn().mockImplementation(async (_id: string, entries: unknown[]) => entries),
    checkWorldBookAutoAssign: vi.fn().mockResolvedValue({ checks: [] }),
    saveWorldBookEntries: vi.fn().mockImplementation(async (_id: string, entries: unknown[]) => entries),
  };
});

import { getCharacterWorldEntries, getWorldBookEntries, saveCharacterWorldEntries, saveWorldBookEntries } from '../api';
import type { WorldBookEntry, WorldBookRecord } from '../api';
import { useAppStore } from '../store';
import WorldBooksModal from './WorldBooksModal.vue';

/** 挂载并等待 onMounted 的两个异步加载落定 */
async function mountModal() {
  setActivePinia(createPinia());
  const store = useAppStore();
  // onMounted → store.loadWorldBooks() 走真实 fetch;替换为 no-op 并直接播种列表
  store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
  const wrapper = mount(WorldBooksModal);
  await Promise.resolve();
  await Promise.resolve();
  return { store, wrapper };
}

describe('WorldBooksModal 组件(M5 补测)', () => {
  beforeEach(() => {
    memStorage.clear();
    vi.clearAllMocks();
  });

  it('挂载后渲染弹窗标题与容器', async () => {
    const { wrapper } = await mountModal();
    expect(wrapper.find('.sv-modal-mask').exists()).toBe(true);
    expect(wrapper.find('.sv-modal-head').text()).toContain('世界书');
  });

  it('列表为空时显示「暂无独立世界书」空态', async () => {
    const { wrapper } = await mountModal();
    expect(wrapper.text()).toContain('暂无独立世界书');
    expect(wrapper.findAll('.sv-wb-row').length).toBe(0);
  });

  it('已加载世界书时逐行渲染,不再显示空态', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.worldBooks = [
      { id: 'wb1', name: '设定集', enabled: true },
      { id: 'wb2', name: '人物志', enabled: false },
    ] as never;
    const wrapper = mount(WorldBooksModal);
    await Promise.resolve();

    expect(wrapper.text()).not.toContain('暂无独立世界书');
    expect(wrapper.findAll('.sv-wb-row').length).toBe(2);
    expect(wrapper.text()).toContain('设定集');
  });

  it('阅读窗口从条目逐级返回，在两本世界书之间往返保留各自的未保存条目', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.worldBooksOpen = true;
    store.worldBooks = ['甲', '乙'].map(id => ({
      id, name: id, entry_count: 0, enabled: true, source: 'upload', created_at: '2026-10-11T00:00:00Z',
    }));
    vi.mocked(getWorldBookEntries).mockImplementation(async () => []);
    const wrapper = mount(WorldBooksModal, { global: { provide: { readerMode: ref(true) } } });
    await flushPromises();
    const open = async (index: number) => {
      const button = wrapper.findAll('button').filter(b => b.text() === '条目')[index];
      await button.trigger('click');
      await flushPromises();
    };
    for (const index of [0, 1]) {
      await open(index);
      const add = wrapper.findAll('button').find(b => b.text().includes('新增条目'));
      if (!add) throw new Error('缺新增条目按钮');
      await add.trigger('click');
      if (index) await add.trigger('click');
      await wrapper.get('[aria-label="上一级"]').trigger('click');
      expect(store.worldBooksOpen).toBe(true);
      expect(wrapper.findAll('.sv-wb-row')).toHaveLength(2);
    }
    for (const index of [0, 1]) {
      await open(index);
      expect(wrapper.findAll('.sv-wb-entry')).toHaveLength(index + 1);
      await wrapper.get('[aria-label="上一级"]').trigger('click');
    }
    expect(getWorldBookEntries).toHaveBeenCalledTimes(2);
    wrapper.unmount();
  });

  it('点击关闭置 worldBooksOpen=false', async () => {
    const { store, wrapper } = await mountModal();
    store.worldBooksOpen = true;

    await wrapper.find('.sv-modal-head button').trigger('click');
    expect(store.worldBooksOpen).toBe(false);
  });

  it('条目表单区分「插入深度」与「扫描窗口」,留空保存不提交 scan_depth(WB-D)', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    const book: WorldBookRecord = {
      id: 'wb1', name: '设定集', entry_count: 1, enabled: true,
      source: 'upload', created_at: '2026-10-11T00:00:00Z',
    };
    store.worldBooks = [book];
    const entry: WorldBookEntry = {
      id: 0, comment: '地点', keys: ['车站'], constant: false, enabled: true,
      content: '车站很繁忙。', position: 2, depth: 1, scan_depth: 2,
    };
    vi.mocked(getWorldBookEntries).mockResolvedValue([{ ...entry }]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    // 取控件并在缺失时抛可读断言(类型护栏 ratchet:不用 x! 逃逸,见 tools/check-type-ratchet.mjs)
    const btn = (txt: string) => {
      const found = wrapper.findAll('button').find((b) => b.text().trim() === txt);
      if (!found) throw new Error(`缺「${txt}」按钮`);
      return found;
    };
    const windowInput = () => {
      const found = wrapper.find('input[title*="scanDepth"]');
      if (!found.exists()) throw new Error('扫描窗口输入项缺失');
      return found;
    };

    await btn('条目').trigger('click');
    await flushPromises();
    await btn('全部展开').trigger('click');
    await wrapper.find('.wb-adv-toggle').trigger('click');

    const texts = wrapper.text();
    expect(texts).toContain('插入深度');
    expect(texts).not.toContain('扫描深度');
    expect(texts).toContain('扫描窗口');
    expect((windowInput().element as HTMLInputElement).value, 'GET 回显的窗口应出现在输入框').toBe('2');

    // 留空 = 不改动:请求体不得出现 scan_depth 键(写 null/0 会把已声明窗口打回 depth 兜底)
    await windowInput().setValue('');
    await btn('保存条目').trigger('click');
    await flushPromises();
    const firstBody = JSON.stringify(vi.mocked(saveWorldBookEntries).mock.calls[0]?.[1]);
    expect(firstBody).not.toContain('scan_depth');
    expect(firstBody).toContain('"depth":1');

    // 填写数值 = 提交该窗口
    await windowInput().setValue('5');
    await btn('保存条目').trigger('click');
    await flushPromises();
    expect(JSON.stringify(vi.mocked(saveWorldBookEntries).mock.calls[1]?.[1])).toContain('"scan_depth":5');
  });

  it('删除条目:基线差集作为 removed 发送,响应合并视图刷新草稿', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    const book: WorldBookRecord = {
      id: 'wb1', name: '设定集', entry_count: 2, enabled: true,
      source: 'upload', created_at: '2026-10-11T00:00:00Z',
    };
    store.worldBooks = [book];
    const a: WorldBookEntry = {
      id: 0, comment: '保留', keys: ['a'], constant: false, enabled: true,
      content: 'A', position: 0,
    };
    const b: WorldBookEntry = {
      id: 1, comment: '删除', keys: ['b'], constant: false, enabled: true,
      content: 'B', position: 0,
    };
    vi.mocked(getWorldBookEntries).mockResolvedValue([{ ...a }, { ...b }]);
    // 模拟服务端响应:删除 id=0,并带回窗口期新增的 id=9
    vi.mocked(saveWorldBookEntries).mockResolvedValueOnce([
      { ...b },
      { ...b, id: 9, comment: '窗口期新增', content: '模型写入' },
    ]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    const btn = (txt: string) => {
      const found = wrapper.findAll('button').find((x) => x.text().trim() === txt);
      if (!found) throw new Error(`缺「${txt}」按钮`);
      return found;
    };
    await btn('条目').trigger('click');
    await flushPromises();
    await wrapper.findAll('button[title="删除条目"]')[0]?.trigger('click');
    await btn('保存条目').trigger('click');
    await flushPromises();

    const call = vi.mocked(saveWorldBookEntries).mock.calls[0];
    expect(call?.[2], '基线有、当前没有的 id 必须进 removed').toEqual([0]);
    expect(call?.[3], '无本地新增时 added 为空').toEqual([]);
    const titles = wrapper.findAll('.wb-title-name').map((x) => x.text().trim());
    expect(titles).toContain('窗口期新增');
  });

  it('本地新增行:与基线差集作为 added 发送,响应重分配后的 id 刷新草稿', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.worldBooks = [{
      id: 'wb1', name: '设定集', entry_count: 1, enabled: true,
      source: 'upload', created_at: '2026-10-11T00:00:00Z',
    }];
    const base: WorldBookEntry = {
      id: 0, comment: '已有', keys: ['a'], constant: false, enabled: true,
      content: 'A', position: 0,
    };
    vi.mocked(getWorldBookEntries).mockResolvedValue([{ ...base }]);
    vi.mocked(saveWorldBookEntries).mockResolvedValueOnce([
      { ...base },
      { ...base, id: 2, comment: '本地新增', content: '本地内容' },
    ]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    const btn = (txt: string) => {
      const found = wrapper.findAll('button').find((x) => x.text().trim() === txt);
      if (!found) throw new Error(`缺「${txt}」按钮`);
      return found;
    };
    await btn('条目').trigger('click');
    await flushPromises();
    await btn('＋ 新增条目').trigger('click');
    await btn('全部展开').trigger('click');
    const areas = wrapper.findAll('textarea.sv-wb-entry-content');
    await areas[areas.length - 1]?.setValue('本地内容');
    await btn('保存条目').trigger('click');
    await flushPromises();

    const call = vi.mocked(saveWorldBookEntries).mock.calls[0];
    expect(call?.[3], '本地新增行 id 必须进 added').toEqual([1]);
    expect(call?.[2], '没有删除时 removed 为空').toEqual([]);
    await btn('全部折叠').trigger('click');
    await btn('全部展开').trigger('click');
    const values = wrapper
      .findAll('textarea.sv-wb-entry-content')
      .map((x) => (x.element as HTMLTextAreaElement).value);
    expect(values).toContain('本地内容');
  });

  it('加载失败:显示 store 错误态,不误显示「暂无独立世界书」', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn(async () => {
      store.worldBooksError = '后端不可用';
    });
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    expect(wrapper.text()).toContain('加载独立世界书失败:后端不可用');
    expect(wrapper.text()).not.toContain('暂无独立世界书');
  });

  it('保存后保留本地空白行:服务端过滤空条目不等于草稿行消失', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.worldBooks = [{
      id: 'wb1', name: '设定集', entry_count: 1, enabled: true,
      source: 'upload', created_at: '2026-10-11T00:00:00Z',
    }];
    const base: WorldBookEntry = {
      id: 0, comment: '已有', keys: ['a'], constant: false, enabled: true,
      content: 'A', position: 0,
    };
    vi.mocked(getWorldBookEntries).mockResolvedValue([{ ...base }]);
    // 服务端按 normalize 口径过滤空白条目,响应只回已有条目
    vi.mocked(saveWorldBookEntries).mockResolvedValueOnce([{ ...base }]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    const btn = (txt: string) => {
      const found = wrapper.findAll('button').find((x) => x.text().trim() === txt);
      if (!found) throw new Error(`缺「${txt}」按钮`);
      return found;
    };
    await btn('条目').trigger('click');
    await flushPromises();
    await btn('＋ 新增条目').trigger('click');
    await btn('保存条目').trigger('click');
    await flushPromises();

    expect(wrapper.findAll('.wb-card').length).toBe(2);
  });

  it('角色卡内嵌世界书:编辑器可用并保存到 saveCharacterWorldEntries(C-2A 拆分前补齐覆盖)', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.characters = [{
      id: 'c1', name: 'c1.png', chara_name: '小春', description: '', file_path: 'c1.png',
      avatar_path: null, created_at: '2026-10-25T00:00:00Z',
    }];
    store.currentCharacterId = 'c1';
    vi.mocked(getCharacterWorldEntries).mockResolvedValue([{
      id: 1, comment: '天气', keys: ['雨'], constant: false, enabled: true,
      content: '今天有雨', position: 1,
    }]);
    vi.mocked(saveCharacterWorldEntries).mockResolvedValue([{
      id: 1, comment: '天气现象', keys: ['雨'], constant: false, enabled: true,
      content: '今天有雨', position: 1,
    }]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    const editCharBtn = wrapper.findAll('button').find((b) => b.text().includes('编辑词条'));
    if (!editCharBtn) throw new Error('缺「编辑词条」按钮');
    await editCharBtn.trigger('click');
    await flushPromises();

    await wrapper.find('.wb-expand-btn').trigger('click');
    const comment = wrapper.find('input.sv-wb-comment');
    expect(comment.exists()).toBe(true);
    await comment.setValue('天气现象');
    const save = wrapper.findAll('button').find((b) => b.text().includes('保存角色卡世界书'));
    if (!save) throw new Error('缺「保存角色卡世界书」按钮');
    await save.trigger('click');
    await flushPromises();

    expect(saveCharacterWorldEntries).toHaveBeenCalledWith(
      'c1',
      expect.arrayContaining([expect.objectContaining({ comment: '天气现象' })]),
      [],
      [],
    );

    const backBtn = wrapper.findAll('button').find((b) => b.text().includes('返回世界书总览'));
    if (!backBtn) throw new Error('缺「返回世界书总览」按钮');
    await backBtn.trigger('click');
    expect(wrapper.text()).toContain('当前对话已激活');
  });

  it('首屏按当前对话已激活与未启用分栏展示，并支持一键开关切换', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.loadWorldBooks = vi.fn().mockResolvedValue(undefined);
    store.updateWorldBook = vi.fn().mockResolvedValue(undefined);
    store.currentCharacterId = 'c1';
    store.characters = [{
      id: 'c1', name: 'c1.png', chara_name: '小春', description: '', file_path: 'c1.png',
      avatar_path: null, created_at: '2026-10-25T00:00:00Z',
    }];
    store.worldBooks = [
      { id: 'wb-on', name: '当前激活书', entry_count: 3, enabled: true, character_id: 'c1', source: 'upload', created_at: '2026-12-09T00:00:00Z' },
      { id: 'wb-off', name: '未启用书', entry_count: 5, enabled: false, source: 'upload', created_at: '2026-12-09T00:00:00Z' },
    ];
    vi.mocked(getCharacterWorldEntries).mockResolvedValueOnce([
      { id: 1, comment: '内嵌设定', keys: ['a'], constant: true, enabled: true, content: 'x', position: 0 },
    ]);
    const wrapper = mount(WorldBooksModal);
    await flushPromises();

    // 角色卡内嵌（1）+ 绑当前角色的独立书（1）= 当前生效 2 本
    expect(wrapper.text()).toContain('当前生效 2 本');
    expect(wrapper.text()).toContain('当前激活书');
    expect(wrapper.text()).toContain('未启用书');

    const switches = wrapper.findAll('button.wb-switch');
    expect(switches.length).toBe(2);
    await switches[0].trigger('click');
    await flushPromises();
    expect(store.updateWorldBook).toHaveBeenCalledWith('wb-on', { enabled: false });
  });
});

it('内嵌世界书保存失败保留并显示正在编辑的词条，可按原内容直接重试', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  vi.spyOn(store, 'loadWorldBooks').mockResolvedValue(undefined);
  store.currentCharacterId = 'c1';
  const entry = { id: 1, comment: '原文', keys: ['雨'], constant: false, enabled: true, content: '天气', position: 1 };
  vi.mocked(getCharacterWorldEntries).mockResolvedValueOnce([entry]);
  vi.mocked(saveCharacterWorldEntries).mockRejectedValueOnce(new Error('断开')).mockResolvedValueOnce([entry]);
  const wrapper = mount(WorldBooksModal);
  try {
    await flushPromises();
    const button = (text: string) => wrapper.findAll('button').find(b => b.text().includes(text))!;
    await button('编辑词条').trigger('click');
    await wrapper.get('.wb-expand-btn').trigger('click');
    await wrapper.get('input.sv-wb-comment').setValue('保留新内容');
    await button('保存角色卡世界书').trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('断开');
    expect((wrapper.get('input.sv-wb-comment').element as HTMLInputElement).value).toBe('保留新内容');
    await button('保存角色卡世界书').trigger('click');
    await flushPromises();
    expect(saveCharacterWorldEntries).toHaveBeenLastCalledWith(
      'c1', expect.arrayContaining([expect.objectContaining({ comment: '保留新内容' })]), [], [],
    );
  } finally { wrapper.unmount(); }
});
