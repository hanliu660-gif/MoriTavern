import { beforeEach, expect, it, vi } from 'vitest';
import type { PluginInfo, PluginLibrary, RunResult } from './contract';
import { pluginApi } from './api';
import { createRuntime } from './runtime';
import { applyPluginTheme, setPluginUi } from './presentation';
import type { StoryState } from './context';

vi.mock('./api', async original => ({ ...await original<typeof import('./api')>(), pluginApi: {
  run: vi.fn(), source: vi.fn(), library: vi.fn(),
} }));
vi.mock('./presentation', () => ({ applyPluginTheme: vi.fn(), setPluginUi: vi.fn(), clearPluginUi: vi.fn(), showPluginDialog: vi.fn() }));
vi.mock('../composables/useFeedback', () => ({ showToast: vi.fn() }));

const state: StoryState = {
  currentCharacterId: null, currentSessionId: null, chatUnavailable: false, chatRevision: 0, generating: false,
  messages: [], sessions: [],
};
const info = (id = 'a.a', revision = 'A'): PluginInfo => ({
  revision, digest: 'X', enabled: true, settings: {}, failures: 0, previous: null, lastError: null,
  manifest: { apiVersion: 1, id, version: '1.0.0', name: id, permissions: ['ui', 'events', 'chat.draft'],
    types: ['panel'], author: 'self', entry: 'main.js', settings: {}, minHostVersion: '0.5.5', assets: [] },
});
const library = (...items: PluginInfo[]): PluginLibrary => ({ libraryId: 'L', safeMode: false, retained: [], items });
const reply = (revision = 'A'): RunResult => ({
  view: { panels: [], buttons: [{ id: 'run', label: 'Go' }], shortcuts: [] },
  actions: [], subscriptions: ['session', 'message'], storage: {}, logs: [], revision, elapsedMs: 5,
});
const api = vi.mocked(pluginApi);
const ui = vi.mocked(setPluginUi);
const effect = vi.fn(async () => ({ type: 'result' as const, ok: true }));
const fault = vi.fn();
const engine = () => createRuntime({
  state, appearance: () => ({ theme: 'wood', dark: false, mobile: false }), effect, fault, trace: vi.fn(),
});
function deferred() {
  let finish: (r: RunResult) => void = () => {};
  const promise = new Promise<RunResult>(resolve => { finish = resolve; });
  return { finish, promise };
}

beforeEach(() => {
  vi.clearAllMocks();
  api.library.mockResolvedValue(library(info()));
  api.run.mockResolvedValue(reply());
  state.chatRevision = 0;
});
it('只执行真实声明的控件，重复点击合并，确认完成后仅有一个回执', async () => {
  const runtime = engine();
  await runtime.sync(library(info()));
  await runtime.click('a.a', 'no');
  expect(api.run).toHaveBeenCalledTimes(1);
  api.run.mockResolvedValueOnce({ ...reply(), actions: [{ type: 'chat.draft', text: '草稿' }] });
  await Promise.all([runtime.click('a.a', 'run'), runtime.click('a.a', 'run')]);
  expect(effect).toHaveBeenCalledTimes(1);
  expect(api.run.mock.calls.map(c => c[1].type)).toEqual(['start', 'action', 'result']);
  runtime.clear();
  expect(applyPluginTheme).toHaveBeenLastCalledWith(null);
});
it('停用或切库时晚到结果不得恢复视图、写入资料或发送回执', async () => {
  const runtime = engine();
  await runtime.sync(library(info()));
  const pending = deferred();
  api.run.mockReturnValueOnce(pending.promise);
  const action = runtime.click('a.a', 'run');
  await vi.waitFor(() => expect(api.run).toHaveBeenCalledTimes(2));
  await runtime.sync({ ...library(), libraryId: 'new' });
  pending.finish({ ...reply(), actions: [{ type: 'chat.draft', text: '不提交' }] });
  await action;
  expect(effect).not.toHaveBeenCalled();
  expect(ui.mock.calls.at(-1)?.[0]).toEqual([]);
});
it('等待期间切换会话时丢弃旧 action，同类通知去重且每个插件串行处理', async () => {
  const runtime = engine();
  await runtime.sync(library(info()));
  const pending = deferred();
  api.run.mockReturnValueOnce(pending.promise);
  const action = runtime.click('a.a', 'run');
  await vi.waitFor(() => expect(api.run).toHaveBeenCalledTimes(2));
  state.chatRevision++;
  const events = [runtime.emit({ type: 'session' }), runtime.emit({ type: 'session' })];
  pending.finish({ ...reply(), actions: [{ type: 'chat.draft', text: '不提交' }] });
  await Promise.all([...events, action]);
  expect(effect).not.toHaveBeenCalled();
  expect(api.run.mock.calls.map(c => c[1].type)).toEqual(['start', 'action', 'session']);
  expect(fault).not.toHaveBeenCalled();
});
it('服务端停用后拒绝真实操作，未授权及失败组件独立撤下，重载旧代次不自动再跑', async () => {
  const runtime = engine();
  const list = library(info(), info('b.b'));
  await runtime.sync(list);
  api.run.mockResolvedValueOnce({ ...reply(), actions: [{ type: 'chat.draft', text: 'x' }] });
  api.library.mockResolvedValue(library(info('b.b')));
  await runtime.click('a.a', 'run');
  expect(effect).not.toHaveBeenCalled();
  expect(fault).toHaveBeenCalledOnce();
  await runtime.sync(list);
  expect(api.run).toHaveBeenCalledTimes(3);
  expect(ui.mock.calls.at(-1)?.[0].map(p => p.id)).toEqual(['b.b']);
  await runtime.sync({ ...list, safeMode: true });
  expect(ui.mock.calls.at(-1)?.[0]).toEqual([]);
});
it('并行运行最多两个；同版本刷新不重复启动；停用运行 stop 一次', async () => {
  const runtime = engine();
  const list = library(...Array.from({ length: 8 }, (_, i) => info('p.' + i)));
  let active = 0, max = 0;
  api.run.mockImplementation(async () => {
    max = Math.max(max, ++active);
    await new Promise(resolve => setTimeout(resolve, 5));
    --active;
    return reply();
  });
  await runtime.sync(list);
  await runtime.sync(list);
  expect(max).toBe(2);
  expect(api.run).toHaveBeenCalledTimes(8);
  await runtime.stop('p.1');
  expect(api.run.mock.calls.at(-1)?.[1]).toEqual({ type: 'stop' });
  runtime.clear();
});
it('同一轮切换角色和会话时，只订阅 session 的插件只收一次通知', async () => {
  const runtime = engine();
  api.run.mockResolvedValue(reply());
  await runtime.sync(library(info()));
  state.chatRevision++;
  await Promise.all([runtime.emit({ type: 'character' }), runtime.emit({ type: 'session' })]);
  expect(api.run.mock.calls.map(c => c[1].type)).toEqual(['start', 'session']);
});
it('点击与队列真正调度之间改变目标也不得运行旧控件', async () => {
  const runtime = engine();
  await runtime.sync(library(info()));
  const click = runtime.click('a.a', 'run');
  ++state.chatRevision;
  await click;
  expect(api.run).toHaveBeenCalledTimes(1);
});
it('无剧情权限的独立按钮可在切换后响应新点击，调度前旧点击仍作废', async () => {
  const runtime = engine();
  const panel = info();
  panel.manifest.permissions = ['ui'];
  api.run.mockResolvedValue({ ...reply(), subscriptions: [] });
  await runtime.sync(library(panel));
  const late = runtime.click('a.a', 'run');
  ++state.chatRevision;
  await late;
  await runtime.emit({ type: 'session' });
  expect(api.run).toHaveBeenCalledTimes(1);
  await runtime.click('a.a', 'run');
  expect(api.run).toHaveBeenCalledTimes(2);
});
