// @vitest-environment happy-dom
import { IDBFactory } from 'fake-indexeddb';
import { mount, flushPromises } from '@vue/test-utils';
import { defineComponent, h, nextTick } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { StudioHost, StudioProposal } from '../studio-contract';
import { usePluginStudio } from './usePluginStudio';
import { demoChange, gate, studioHost } from './studio.test-helpers';
import { draftBook } from './drafts';
import { blankProject } from './files';

beforeEach(() => { vi.stubGlobal('indexedDB', new IDBFactory()); });
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

async function session(host: StudioHost = studioHost()) {
  const holder = mount(defineComponent({
    setup() {
      const s = usePluginStudio(() => host);
      return { getStudio: () => s };
    },
    render() { return h('div'); },
  }));
  await flushPromises();
  const s = holder.vm.getStudio();
  s.openSource(blankProject());
  await nextTick();
  return { host, s, holder };
}

it('AI 生成期间改动正文时阻止覆盖，取消后丢弃迟到提议', async () => {
  const { host, s, holder } = await session();
  const pending = gate<StudioProposal>();
  vi.mocked(host.propose).mockReturnValueOnce(pending.promise);
  s.setInstruction('做一个面板');
  const go = s.generate();
  s.editText('main.js', 'const manual = 1;');
  pending.finish(demoChange());
  await go;
  expect(s.conflict.value).toBe(true);
  await s.applyProposal();
  expect(s.work.value?.files.find(f => f.path === 'main.js')?.text).toBe('const manual = 1;');
  s.rejectProposal();
  const late = gate<StudioProposal>();
  vi.mocked(host.propose).mockReturnValueOnce(late.promise);
  const sending = s.generate();
  s.cancelGeneration();
  expect(vi.mocked(host.propose).mock.calls.at(-1)?.[1].aborted).toBe(true);
  late.finish(demoChange());
  await sending;
  expect(s.proposal.value).toBeNull();
  expect(s.busy.value).toBe('');
  holder.unmount();
});

it('未通过检查或存储失败时绝不应用提案，撤销和恢复不改写既有版本', async () => {
  const { host, s, holder } = await session();
  s.setInstruction('调整起始文字');
  const initial = s.work.value;
  vi.mocked(host.inspect).mockRejectedValueOnce(new Error('脚本有误'));
  await s.generate();
  expect(s.work.value).toBe(initial);
  expect(s.error.value).toContain('脚本有误');
  await s.generate();
  vi.spyOn(indexedDB, 'open').mockImplementationOnce(() => { throw new Error('库不可用'); });
  await s.applyProposal();
  expect(s.error.value).toContain('库不可用');
  expect(s.work.value).toBe(initial);
  expect(s.proposal.value).toBeTruthy();
  await s.applyProposal();
  const saved = s.head.value;
  if (!saved) throw new Error('未找到采纳快照');
  expect(saved.versions.map(v => v.label)).toEqual(['采纳 AI', '采纳前']);
  expect(s.dirty.value).toBe(false);
  s.undo();
  expect(s.work.value?.files).toEqual(initial?.files);
  expect(s.dirty.value).toBe(true);
  s.redo();
  expect(s.dirty.value).toBe(false);
  await s.restore(saved.versions[1].revision);
  expect(s.work.value?.files).toEqual(initial?.files);
  expect(s.dirty.value).toBe(true);
  expect((await draftBook(host.libraryId).load(saved.id)).head.revision).toBe(2);
  holder.unmount();
});

it('只读检查待办、禁重复提交、失败回退、取消安装都不会触发其他动作', async () => {
  const { host, s, holder } = await session();
  s.editText('main.js', 'const invalid = ;');
  await s.perform('pack');
  expect(s.error.value).toContain('语法');
  expect(host.pack).not.toHaveBeenCalled();
  s.editText('main.js', 'mori.ui.toast("test");');
  const pending = gate<void>();
  vi.mocked(host.pack).mockReturnValueOnce(pending.promise);
  const first = s.perform('pack');
  await s.perform('install');
  await s.perform('pack');
  await vi.waitFor(() => expect(host.pack).toHaveBeenCalledTimes(1));
  expect(host.install).not.toHaveBeenCalled();
  pending.finish();
  await first;
  vi.mocked(host.install).mockResolvedValueOnce(false);
  await s.perform('install');
  expect(s.notice.value).toContain('取消');
  expect(s.dirty.value).toBe(true);
  holder.unmount();
});

it('关闭时保留草稿的选择可撤回，失败继续停在编辑页，卸载后取消生成', async () => {
  const { host, s, holder } = await session();
  s.editText('main.js', '正在修改');
  const close = s.requestClose();
  expect(await s.requestClose()).toBe(false);
  s.answer('cancel');
  expect(await close).toBe(false);
  expect(s.work.value?.files.find(f => f.path === 'main.js')?.text).toBe('正在修改');
  vi.spyOn(indexedDB, 'open').mockImplementationOnce(() => { throw new Error('无法保存'); });
  const save = s.requestClose();
  await s.answer('save');
  expect(await save).toBe(false);
  expect(s.error.value).toContain('无法保存');
  s.setInstruction('补全主程序');
  const wait = gate<StudioProposal>();
  vi.mocked(host.propose).mockReturnValueOnce(wait.promise);
  const run = s.generate();
  holder.unmount();
  expect(vi.mocked(host.propose).mock.calls[0][1].aborted).toBe(true);
  wait.finish(demoChange());
  await run;
  expect(s.proposal.value).toBeNull();
});

it('另一个窗口先提交后保留本地编辑，另存独立副本可恢复，旧稿不被覆盖', async () => {
  const { host, s, holder } = await session();
  await s.save();
  const head = s.head.value;
  const original = s.work.value;
  if (!head || !original) throw new Error('没有草稿');
  const book = draftBook(host.libraryId);
  await book.save(head.id, head.revision, { ...original, name: '其他窗口' }, '其他窗口保存');
  s.setName('本机修改');
  expect(await s.save()).toBe(false);
  expect(s.error.value).toContain('另存副本');
  expect(s.dirty.value).toBe(true);
  expect(await s.restore(1)).toBe(false);
  expect(s.work.value?.name).toBe('本机修改');
  expect(await s.save(true)).toBe(true);
  const copy = s.head.value;
  if (!copy) throw new Error('没有独立副本');
  expect(copy.id).not.toBe(head.id);
  expect((await book.load(head.id)).work.name).toBe('其他窗口');
  expect((await book.load(copy.id)).work.name).toBe('本机修改');
  holder.unmount();
});

it('生成中退出可取消，确认放弃后再打开新稿，迟到回复和旧发送偏好不会跟随', async () => {
  const { host, s, holder } = await session();
  s.shareText('main.js', false);
  s.shareHistory(true);
  s.setInstruction('仅生成说明');
  const late = gate<StudioProposal>();
  vi.mocked(host.propose).mockReturnValueOnce(late.promise);
  const waiting = s.generate();
  const leave = s.goHome();
  s.answer('cancel');
  await leave;
  expect(s.busy.value).toBe('generate');
  expect(vi.mocked(host.propose).mock.calls[0][1].aborted).toBe(false);
  const discard = s.goHome();
  s.answer('confirm');
  await discard;
  expect(vi.mocked(host.propose).mock.calls[0][1].aborted).toBe(true);
  s.openSource();
  late.finish(demoChange());
  await waiting;
  expect(s.work.value?.instruction).toBe('');
  expect(s.selected.value).toEqual(['manifest.json', 'main.js']);
  expect(s.sendHistory.value).toBe(false);
  expect(s.proposal.value).toBeNull();
  expect(s.error.value).toBe('');
  holder.unmount();
});

it('导出前取消挂载时，延迟返回的检查结果不能触发真实打包或安装', async () => {
  const { s, host, holder } = await session();
  const check = gate<Awaited<ReturnType<StudioHost['inspect']>>>();
  const value = s.work.value;
  if (!value) throw new Error('没有工程');
  const response = await host.inspect(value.files);
  vi.mocked(host.inspect).mockClear().mockReturnValueOnce(check.promise);
  const job = s.perform('pack');
  await vi.waitFor(() => expect(host.inspect).toHaveBeenCalledOnce());
  holder.unmount();
  check.finish(response);
  expect(await job).toBe(false);
  expect(host.pack).not.toHaveBeenCalled();
  expect(host.install).not.toHaveBeenCalled();
});
