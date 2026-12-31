// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { computed, ref } from 'vue';
import { READER_REPLIES } from '../composables/readerReplies';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as api from '../api';
import { useAppStore } from '../store';
import * as feedback from '../composables/useFeedback';
import * as exportFile from '../exportFile';
import QuickRepliesModal from './QuickRepliesModal.vue';

const record = (id: number) => ({
  id, name: '名称' + id, label: '短名' + id, content: '内容' + id, enabled: true, position: 0, sort_order: 3 - id,
});
beforeEach(() => {
  setActivePinia(createPinia());
  useAppStore().quickRepliesOpen = true;
  vi.spyOn(api,'listQuickReplies').mockResolvedValue([record(1),record(2)]);
});
afterEach(() => vi.restoreAllMocks());

it('按用户指定顺序展示，按正文搜索，编辑只提交变更项', async () => {
  const update = vi.spyOn(api,'updateQuickReply').mockResolvedValue({ ...record(1), content: '新内容' });
  const w = mount(QuickRepliesModal);
  await flushPromises();
  expect(useAppStore().quickReplies.map(d => d.id)).toEqual([2,1]);
  await w.get('[type=search]').setValue('内容1');
  expect(w.findAll('.qr-select')).toHaveLength(1);
  await w.get('.qr-select').trigger('click');
  await w.get('textarea').setValue('新内容');
  await w.get('[data-save]').trigger('click');
  await flushPromises();
  expect(update).toHaveBeenCalledTimes(1);
  expect(update).toHaveBeenCalledWith(1,expect.objectContaining({ content:'新内容' }));
  w.unmount();
});

it('新增时直接进入编辑，未保存关闭需确认，取消后保留输入', async () => {
  const confirm = vi.spyOn(feedback,'askConfirm').mockResolvedValue(false);
  const w = mount(QuickRepliesModal);
  await flushPromises();
  await w.get('[data-add]').trigger('click');
  await w.get('textarea').setValue('试写');
  await w.get('[aria-label="关闭快速回复"]').trigger('click');
  await flushPromises();
  expect(confirm).toHaveBeenCalledOnce();
  expect(useAppStore().quickRepliesOpen).toBe(true);
  expect(w.get('textarea').element.value).toBe('试写');
  w.unmount();
});

it('分批创建中途失败后再保存不重复创建成功项', async () => {
  vi.mocked(api.listQuickReplies).mockResolvedValue([]);
  const add = vi.spyOn(api,'createQuickReply')
    .mockResolvedValueOnce({ ...record(3), sort_order:1, name:'甲', label:'', content:'正文' })
    .mockRejectedValueOnce(new Error('暂时不可用'))
    .mockResolvedValueOnce({ ...record(4), sort_order:2, name:'乙', label:'', content:'正文' });
  const w = mount(QuickRepliesModal);
  await flushPromises();
  for (const name of ['甲','乙']) {
    await w.get('[data-add]').trigger('click');
    await w.get('[aria-label="回复名称"]').setValue(name);
    await w.get('textarea').setValue('正文');
  }
  await w.get('[data-save]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('暂时不可用');
  await w.get('[data-save]').trigger('click');
  await flushPromises();
  expect(add.mock.calls.map(([d]) => d.name)).toEqual(['甲','乙','乙']);
  w.unmount();
});

it('无法加载时阻止在空白列表上编辑，允许重试', async () => {
  vi.mocked(api.listQuickReplies).mockRejectedValueOnce(new Error('离线'));
  const w = mount(QuickRepliesModal);
  await flushPromises();
  expect(w.text()).toContain('重试');
  expect(w.find('[data-add]:enabled').exists()).toBe(false);
  await w.get('[data-retry]').trigger('click');
  await flushPromises();
  expect(w.findAll('.qr-select')).toHaveLength(2);
  w.unmount();
});

it('嵌入设置后只在原位展开编辑，不创建第二层窗口或重复的导航', async () => {
  const store = useAppStore();
  store.quickRepliesOpen = false;
  store.settingsOpen = true;
  const w = mount(QuickRepliesModal, { props: { embedded: true } });
  await flushPromises();
  expect(w.find('.sv-modal-mask, [role=dialog], .sv-modal-head').exists()).toBe(false);
  expect(w.find('textarea').exists()).toBe(false);
  const rows = w.findAll('.qr-select');
  await rows[0].trigger('click');
  expect(rows[0].attributes('aria-expanded')).toBe('true');
  expect(w.get('textarea').element.value).toBe('内容2');
  await rows[1].trigger('click');
  expect(w.findAll('textarea')).toHaveLength(1);
  expect(w.get('textarea').element.value).toBe('内容1');
  await rows[1].trigger('click');
  expect(w.find('textarea').exists()).toBe(false);
  w.unmount();
});

it('设置返回和关闭均等待快速回复的放弃确认，取消后可接着写', async () => {
  const store = useAppStore();
  store.quickRepliesOpen = false;
  store.settingsOpen = true;
  const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const w = mount(QuickRepliesModal, { props: { embedded: true } });
  await flushPromises();
  await w.get('[data-add]').trigger('click');
  await w.get('textarea').setValue('继续修改');
  expect(store.requestSettingsClose()).toBe(false);
  await flushPromises();
  expect(store.settingsOpen).toBe(true);
  expect(w.get('textarea').element.value).toBe('继续修改');
  expect(store.requestSettingsClose()).toBe(false);
  await flushPromises();
  expect(store.settingsOpen).toBe(false);
  expect(confirm).toHaveBeenCalledTimes(2);
  w.unmount();
});

it('在搜索结果中编辑正文，即使不再匹配也保留编辑位置', async () => {
  const w = mount(QuickRepliesModal, { props: { embedded: true } });
  await flushPromises();
  await w.get('[type=search]').setValue('内容1');
  await w.get('.qr-select').trigger('click');
  await w.get('textarea').setValue('完全换掉正文');
  expect(w.get('textarea').element.value).toBe('完全换掉正文');
  expect(w.get('.qr-select').attributes('aria-expanded')).toBe('true');
  await w.get('.qr-select').trigger('click');
  expect(w.text()).toContain('没有匹配');
  w.unmount();
});

it('同页可选填入或发送，停用、未保存及受阻时不可使用', async () => {
  localStorage.removeItem('kedai.quick-reply-auto-send.v1');
  vi.mocked(api.listQuickReplies).mockResolvedValue([{ ...record(1), enabled: false }, record(2)]);
  const blocked = ref(false);
  const use = vi.fn();
  const w = mount(QuickRepliesModal, {
    props: { embedded: true },
    global: { provide: { [READER_REPLIES]: { blocked: computed(() => blocked.value), use } } },
  });
  await flushPromises();
  expect(w.findAll('[data-use]')).toHaveLength(1);
  expect(w.get('[data-use]').text()).toBe('填入');
  await w.get('[data-use]').trigger('click');
  expect(use).toHaveBeenCalledWith(record(2));
  await w.get('[data-mode="send"]').trigger('click');
  expect(w.get('[data-use]').text()).toBe('发送');
  expect(w.text()).toContain('消耗额度');
  blocked.value = true;
  await flushPromises();
  expect(w.get('[data-use]').attributes('disabled')).toBeDefined();
  blocked.value = false;
  await w.get('[data-mode="draft"]').trigger('click');
  await w.get('.qr-select').trigger('click');
  await w.get('textarea').setValue('修改中');
  expect(w.get('[data-use]').attributes('disabled')).toBeDefined();
  expect(w.text()).toContain('保存');
  expect(use).toHaveBeenCalledTimes(1);
  w.unmount();
});

it('导入只修改草稿，导出保留酒馆模板标签、正文、停用状态和排序', async () => {
  const row = { title: '回忆', label: '往事', message: '回忆\n上次相遇。', disabled: true, position: 3 };
  const file = new File([JSON.stringify({ qrList: [row] })], 'replies.json');
  vi.mocked(api.listQuickReplies).mockResolvedValue([]);
  const create = vi.spyOn(api, 'createQuickReply');
  const download = vi.spyOn(exportFile, 'saveExportFile').mockResolvedValue({
    saved: false, via: 'browser', fileName: 'replies.json', locationLabel: '',
  });
  const w = mount(QuickRepliesModal, { props: { embedded: true } });
  await flushPromises();
  const picker = w.get('input[type=file]');
  Object.defineProperty(picker.element, 'files', { value: [file] });
  await picker.trigger('change');
  await flushPromises();
  expect(w.get('textarea').element.value).toBe(row.message);
  expect(w.get('.qr-select').text()).toContain('已停用');
  await w.findAll('button').find(b => b.text() === '导出 JSON')!.trigger('click');
  expect(JSON.parse(String(download.mock.calls[0][1])).qrList).toEqual([{ ...row, id: 1 }]);
  expect(create).not.toHaveBeenCalled();
  w.unmount();
});

it('保存进行中重复关闭不会丢弃内容，保存成功后可正常离开设置', async () => {
  const store = useAppStore();
  store.settingsOpen = true;
  const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
  let finish!: (row: api.QuickReplyRecord) => void;
  vi.spyOn(api, 'updateQuickReply').mockImplementation(() => new Promise(resolve => { finish = resolve; }));
  const w = mount(QuickRepliesModal, { props: { embedded: true } });
  await flushPromises();
  await w.get('.qr-select').trigger('click');
  await w.get('textarea').setValue('改过的正文');
  await w.get('[data-save]').trigger('click');
  expect(store.requestSettingsClose()).toBe(false);
  expect(store.requestSettingsClose()).toBe(false);
  expect(confirm).not.toHaveBeenCalled();
  finish({ ...record(2), content: '改过的正文' });
  await flushPromises();
  expect(store.quickReplies[0].content).toBe('改过的正文');
  expect(store.requestSettingsClose()).toBe(true);
  w.unmount();
});
