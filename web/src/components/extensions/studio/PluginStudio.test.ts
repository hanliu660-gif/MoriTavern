// @vitest-environment happy-dom
import { IDBFactory } from 'fake-indexeddb';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { nextTick } from 'vue';
import { requestTopDialogClose } from '../../../composables/useDialogFocus';
import { afterEach, beforeEach, it, expect, vi } from 'vitest';
import { studioHost, demoChange, gate, reply } from '../../../extensions/studio/studio.test-helpers';
import { blankProject, readManifest } from '../../../extensions/studio/files';
import { officialExamples } from '../../../extensions/examples';
import { draftBook } from '../../../extensions/studio/drafts';
import type { StudioExample, StudioHost, StudioProposal, StudioSource } from '../../../extensions/studio-contract';
import PluginStudio from './PluginStudio.vue';
import StudioWorkspace from './StudioWorkspace.vue';
import StudioFiles from './StudioFiles.vue';
import StudioEditor from './StudioEditor.vue';
import StudioAssistant from './StudioAssistant.vue';
import StudioHistory from './StudioHistory.vue';
import StudioPreview from './StudioPreview.vue';

beforeEach(() => { vi.stubGlobal('indexedDB', new IDBFactory()); });
const pages: VueWrapper[] = [];
afterEach(() => {
  for (const page of pages.splice(0)) page.unmount();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function page(initial?: StudioSource, host: StudioHost = studioHost()) {
  const wrapper = mount(PluginStudio, { props: { host, initial }, attachTo: document.body });
  pages.push(wrapper);
  await flushPromises();
  if (initial) await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  const click = async (name: string) => {
    const btn = wrapper.findAll('button').find(b => (b.attributes('aria-label') ?? b.text()).trim() === name);
    if (!btn) throw new Error('没找到按钮「' + name + '」');
    await btn.trigger('click');
    if (name === '新建空白插件') await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  };
  const code = () => wrapper.get<HTMLTextAreaElement>('[aria-label="文件正文"]');
  return { host, wrapper, code, click };
}

it('从空白工程创建文本、改名、移除再撤销，主文件有保护，编辑器接受手写代码', async () => {
  const { wrapper, click, code } = await page();
  await click('新建空白插件');
  expect(wrapper.getComponent(StudioFiles).text()).toContain('manifest.json');
  expect(wrapper.getComponent(StudioEditor).text()).toContain('main.js');
  expect(wrapper.find('[aria-label="移除当前文件"]').exists()).toBe(false);
  await code().setValue('mori.ui.toast("读书");');
  await click('新建文本');
  await wrapper.get('[aria-label="新文件路径"]').setValue('locales/zh.json');
  await click('创建文件');
  await code().setValue('{"lang":"中文"}');
  await click('重命名当前文件');
  await wrapper.get('[aria-label="修改文件路径"]').setValue('locales/中文.json');
  await click('确认改名');
  await click('移除当前文件');
  await click('移除文件');
  expect(wrapper.getComponent(StudioFiles).text()).not.toContain('locales/中文.json');
  await click('撤销');
  await click('打开 locales/中文.json');
  expect(code().element.value).toBe('{"lang":"中文"}');
  await click('重做');
  expect(wrapper.getComponent(StudioFiles).text()).not.toContain('locales/中文.json');
  expect(code().element.value).toContain('读书');
});

it('接收已安装项独立副本，退出确认可取消、可保存、可从历史恢复或另存，删除需要确认', async () => {
  const source = blankProject();
  const original = JSON.stringify(source);
  const { wrapper, click, host, code } = await page(source);
  await wrapper.get('[aria-label="草稿名称"]').setValue('山林');
  await code().setValue('const first = 1;');
  expect(JSON.stringify(source)).toBe(original);
  const leaving = wrapper.vm.requestClose();
  await nextTick();
  expect(wrapper.get('[role="alertdialog"]').text()).toContain('未保存');
  await click('取消');
  expect(await leaving).toBe(false);
  const back = wrapper.vm.requestClose();
  await nextTick();
  expect(requestTopDialogClose()).toBe(true);
  expect(await back).toBe(false);
  expect(code().element.value).toContain('first');
  await click('全部草稿');
  await click('保存并离开');
  await vi.waitFor(() => expect(wrapper.text()).toContain('山林'));
  await click('打开草稿 山林');
  await vi.waitFor(() => expect(code().element.value).toContain('first'));
  await code().setValue('const second = 2;');
  await click('保存版本');
  await vi.waitFor(() => expect(wrapper.text()).toContain('已保存版本 2'));
  await click('版本');
  await vi.waitFor(() => expect(wrapper.getComponent(StudioHistory).text()).toContain('手动保存'));
  await click('恢复版本 1');
  await vi.waitFor(() => expect(code().element.value).toContain('first'));
  await click('另存副本');
  await vi.waitFor(() => expect(wrapper.text()).toContain('已另存'));
  expect(await wrapper.vm.requestClose()).toBe(true);
  await click('全部草稿');
  await vi.waitFor(() => expect(wrapper.findAll('[aria-label="打开草稿 山林"]')).toHaveLength(2));
  await click('删除草稿 山林');
  await click('取消');
  expect(await draftBook(host.libraryId).list()).toHaveLength(2);
  await click('删除草稿 山林');
  await click('删除草稿');
  await vi.waitFor(async () => expect(await draftBook(host.libraryId).list()).toHaveLength(1));
});

it('展示 AI 上下文、文本差异和历史选择，不渲染回复里的标记；明确采纳后才改正文', async () => {
  const { host, click, wrapper, code } = await page();
  await click('打开示例 纸间测试');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  const before = code().element.value;
  const ask = () => wrapper.get('[aria-label="给 AI 的制作说明"]');
  await ask().setValue('写个欢迎提示');
  await wrapper.get('[aria-label="发送 manifest.json"]').setValue(false);
  await click('生成提案');
  await vi.waitFor(() => expect(wrapper.getComponent(StudioAssistant).text()).toContain('调整初始面板'));
  expect(vi.mocked(host.propose).mock.calls[0][0]).toEqual({
    instruction: '写个欢迎提示', history: [], files: [{ path: 'main.js', text: before }],
  });
  expect(code().element.value).toBe(before);
  expect(wrapper.getComponent(StudioAssistant).find('b').exists()).toBe(false);
  await click('放弃提案');
  expect(code().element.value).toBe(before);
  await click('生成提案');
  await vi.waitFor(() => expect(wrapper.text()).toContain('采纳并保存'));
  await click('采纳并保存');
  await vi.waitFor(() => expect(code().element.value).toContain('未执行'));
  expect(host.preview).not.toHaveBeenCalled();
  expect(host.install).not.toHaveBeenCalled();
  await wrapper.get('[aria-label="发送制作历史"]').setValue(true);
  await ask().setValue('继续');
  const deferred = gate<StudioProposal>();
  vi.mocked(host.propose).mockReturnValueOnce(deferred.promise);
  await click('生成提案');
  expect(vi.mocked(host.propose).mock.calls.at(-1)?.[0].history).toHaveLength(2);
  await click('取消生成');
  deferred.finish(demoChange());
  await flushPromises();
  expect(wrapper.text()).not.toContain('采纳并保存');
});

it('模拟预览中按钮只回送预览，动作、日志与异常主题均不外溢，手机和夜间可重试', async () => {
  const before = document.documentElement.outerHTML.split('>')[0];
  const { wrapper, click, host, code } = await page(blankProject());
  const palette = {
    background: 'var(--unknown)', surface: '#222222', text: '#ffffff',
    accent: '#808080', button: '#333333', buttonText: '#ffffff',
  };
  const original = reply();
  vi.mocked(host.preview).mockResolvedValue(reply({
    view: { ...original.view, theme: { light: palette, dark: palette, font: 'system' } },
    actions: [{ type: 'chat.draft', text: '不会写入真实输入框' }], storage: { count: 2 },
    logs: [{ level: 'warn', text: '<b>这是模拟日志</b>' }], subscriptions: ['theme', 'message'],
  }));
  await click('运行预览');
  await vi.waitFor(() => expect(wrapper.getComponent(StudioPreview).text()).toContain('记一笔'));
  await click('记一笔');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(2));
  expect(vi.mocked(host.preview).mock.calls[1][0]).toMatchObject({ event: { type: 'action', id: 'mark' }, storage: { count: 2 } });
  expect(wrapper.text()).toContain('不会写入真实输入框');
  expect(wrapper.text()).toContain('<b>这是模拟日志</b>');
  expect(wrapper.getComponent(StudioPreview).find('b').exists()).toBe(false);
  await click('模拟手机');
  await vi.waitFor(() => expect(vi.mocked(host.preview).mock.calls.at(-1)?.[0].appearance?.mobile).toBe(true));
  await click('模拟夜间');
  await vi.waitFor(() => expect(vi.mocked(host.preview).mock.calls.at(-1)?.[0].event).toEqual({ type: 'theme', text: 'dark' }));
  await click('模拟新消息');
  await vi.waitFor(() => expect(vi.mocked(host.preview).mock.calls.at(-1)?.[0].event.type).toBe('message'));
  expect(host.install).not.toHaveBeenCalled();
  expect(host.propose).not.toHaveBeenCalled();
  expect(wrapper.get('[data-mori-sample]').attributes('style')).not.toContain('--unknown');
  expect(document.documentElement.outerHTML.split('>')[0]).toBe(before);
  await code().setValue('mori.ui.toast("新稿");');
  expect(wrapper.text()).not.toContain('不会写入真实输入框');
});

it('检查、导出与安装分别执行，失败留在工作台，示例副本包含真实资源', async () => {
  const host = studioHost();
  const examples = officialExamples();
  host.examples = examples;
  const { wrapper, click } = await page(undefined, host);
  await click('打开示例 ' + host.examples[0].name);
  await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  const path = readManifest(examples[0].files).assets[0];
  await click('打开 ' + path);
  expect(wrapper.getComponent(StudioEditor).get('img').attributes('src')).toMatch(/^data:image\/png;base64,/);
  await click('检查插件');
  await vi.waitFor(() => expect(wrapper.text()).toContain('检查通过'));
  vi.mocked(host.pack).mockRejectedValueOnce(new Error('保存包失败'));
  await click('导出插件');
  await vi.waitFor(() => expect(wrapper.text()).toContain('保存包失败'));
  expect(host.install).not.toHaveBeenCalled();
  await click('导出插件');
  await vi.waitFor(() => expect(host.pack).toHaveBeenCalledTimes(2));
  await click('安装插件');
  await vi.waitFor(() => expect(host.install).toHaveBeenCalledTimes(1));
  expect(host.install).toHaveBeenLastCalledWith(examples[0].files);
  expect(wrapper.findComponent(StudioEditor).exists()).toBe(true);
});

it('模拟表单的空数字、未应用值和失败提交不会改变操作上下文，重置不带 storage', async () => {
  const source = blankProject();
  const manifest = readManifest(source.files);
  manifest.permissions.push('settings');
  manifest.settings = { amount: { type: 'number', default: 2, label: '几条记录', min: 1, max: 20 } };
  source.files[0] = { path: 'manifest.json', text: JSON.stringify(manifest) };
  const { host, wrapper, click } = await page(source);
  const recent = () => vi.mocked(host.preview).mock.calls.at(-1)?.[0];
  await click('运行预览');
  await vi.waitFor(() => expect(wrapper.getComponent(StudioPreview).text()).toContain('几条记录'));
  expect(recent()?.storage).toBeUndefined();
  const number = wrapper.getComponent(StudioPreview).get('input[type="number"]');
  await number.setValue('');
  await click('记一笔');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(2));
  expect(recent()?.settings).toEqual({ amount: 2 });
  expect(recent()?.storage).toEqual({});
  await number.setValue('10');
  await click('模拟手机');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(3));
  expect(recent()?.settings).toEqual({ amount: 2 });
  vi.mocked(host.preview).mockRejectedValueOnce(new Error('模拟更新失败'));
  await click('应用到预览');
  await vi.waitFor(() => expect(wrapper.text()).toContain('模拟更新失败'));
  expect(recent()?.settings).toEqual({ amount: 10 });
  await click('记一笔');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(5));
  expect(recent()?.settings).toEqual({ amount: 2 });
  await click('应用到预览');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(6));
  await click('记一笔');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(7));
  expect(recent()?.settings).toEqual({ amount: 10 });
  await click('重置预览');
  await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(8));
  expect(recent()?.settings).toEqual({ amount: 2 });
  expect(recent()?.storage).toBeUndefined();
});

it('示例首次读取失败可在主页重试，重试导出保留完整 PNG 和文稿', async () => {
  const host = studioHost();
  const [paper] = officialExamples();
  const load = vi.fn(async () => paper).mockRejectedValueOnce(new Error('失败的底层地址'));
  host.examples = [{ id: paper.id, name: paper.name, summary: paper.summary, load }];
  const { wrapper, click } = await page(undefined, host);
  expect(load).not.toHaveBeenCalled();
  await click('打开示例 ' + paper.name);
  await vi.waitFor(() => expect(wrapper.text()).toContain('请重新选择示例'));
  expect(wrapper.text()).not.toContain('失败的底层地址');
  expect(wrapper.find('[aria-label="文件正文"]').exists()).toBe(false);
  await click('打开示例 ' + paper.name);
  await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  await click('打开 ' + readManifest(paper.files).assets[0]);
  expect(wrapper.getComponent(StudioEditor).get('img').attributes('src')).toMatch(/^data:image\/png;base64,/);
  await click('导出插件');
  await vi.waitFor(() => expect(host.pack).toHaveBeenCalledWith(paper.files));
  expect(load).toHaveBeenCalledTimes(2);
});

it('正在打开的示例不能覆盖后选的示例、空白草稿或退出状态', async () => {
  for (const action of ['另一个示例', '新建空白插件', '退出']) {
    const host = studioHost();
    const [paper, journal] = officialExamples();
    const first = gate<StudioExample>();
    const load = vi.fn(() => first.promise);
    host.examples = [{ id: paper.id, name: paper.name, summary: paper.summary, load }, journal];
    const { wrapper, click } = await page(undefined, host);
    await click('打开示例 ' + paper.name);
    expect(load).toHaveBeenCalledOnce();
    if (action === '退出') expect(await wrapper.vm.requestClose()).toBe(true);
    else await click(action === '另一个示例' ? '打开示例 ' + journal.name : action);
    first.finish(paper);
    await flushPromises();
    if (action === '退出') expect(wrapper.find('.ms-work').exists()).toBe(false);
    else {
      const current = wrapper.get<HTMLInputElement>('[aria-label="草稿名称"]').element.value;
      expect(current).not.toBe(paper.name);
      if (action === '另一个示例') expect(current).toBe(journal.name);
    }
  }
});

it('示例清单与所选项目不符时不打开错误项目', async () => {
  const host = studioHost();
  const [paper, journal] = officialExamples();
  host.examples = [{ id: paper.id, name: paper.name, summary: paper.summary, load: async () => journal }];
  const { wrapper, click } = await page(undefined, host);
  await click('打开示例 ' + paper.name);
  await vi.waitFor(() => expect(wrapper.text()).toContain('请重新选择示例'));
  expect(wrapper.find('.ms-work').exists()).toBe(false);
});

it('进入编辑器时不创建预览和版本，打开后保留编辑内容，回到主页释放面板', async () => {
  const { wrapper, click, code } = await page();
  expect(wrapper.findComponent(StudioWorkspace).exists()).toBe(false);
  await click('新建空白插件');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioFiles).exists()).toBe(true));
  expect(wrapper.getComponent(StudioWorkspace).props('studio').file?.path).toBe('main.js');
  expect(wrapper.findComponent(StudioHistory).exists()).toBe(false);
  expect(wrapper.findComponent(StudioPreview).exists()).toBe(false);
  await code().setValue('const typed = 1;');
  await click('版本');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioHistory).exists()).toBe(true));
  await click('预览');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioPreview).exists()).toBe(true));
  expect(code().element.value).toBe('const typed = 1;');
  await click('全部草稿');
  await click('放弃修改');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioFiles).exists()).toBe(false));
  expect(wrapper.findComponent(StudioWorkspace).exists()).toBe(false);
  expect(wrapper.findComponent(StudioPreview).exists()).toBe(false);
  expect(wrapper.findComponent(StudioHistory).exists()).toBe(false);
});

it('开始读示例后仍可打开本机草稿，迟到的读取不会改掉当前文稿', async () => {
  const host = studioHost();
  const [paper] = officialExamples();
  const book = draftBook(host.libraryId);
  const draft = { ...blankProject(), name: '山雾', instruction: '', history: [] };
  await book.save('local-draft', null, draft, '第一版');
  const pending = gate<StudioExample>();
  host.examples = [{ id: paper.id, name: paper.name, summary: paper.summary, load: () => pending.promise }];
  const { wrapper, click, code } = await page(undefined, host);
  await vi.waitFor(() => expect(wrapper.find('[aria-label="打开草稿 山雾"]').exists()).toBe(true));
  await click('打开示例 ' + paper.name);
  await click('打开草稿 山雾');
  await vi.waitFor(() => expect(wrapper.findComponent(StudioEditor).exists()).toBe(true));
  await code().setValue('const handWritten = 31;');
  pending.finish(paper);
  await flushPromises();
  expect(wrapper.get<HTMLInputElement>('[aria-label="草稿名称"]').element.value).toBe('山雾');
  expect(code().element.value).toBe('const handWritten = 31;');
  expect(wrapper.text()).not.toContain('请重新选择示例');
  expect(await book.list()).toHaveLength(1);
});

it('宿主换到同库的新目录后忽略旧示例的迟到结果', async () => {
  const host = studioHost();
  const [paper] = officialExamples();
  const pending = gate<StudioExample>();
  host.examples = [{ id: paper.id, name: paper.name, summary: paper.summary, load: () => pending.promise }];
  const { wrapper, click } = await page(undefined, host);
  await click('打开示例 ' + paper.name);
  await wrapper.setProps({ host: studioHost(host.libraryId) });
  pending.finish(paper);
  await flushPromises();
  expect(wrapper.find('.ms-work').exists()).toBe(false);
  expect(wrapper.text()).toContain('纸间测试');
  expect(wrapper.text()).not.toContain('请重新选择示例');
});
