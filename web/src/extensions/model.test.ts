import { beforeEach, expect, it, vi } from 'vitest';
import { runModel, proposeEdits } from './model';
import { askConfirm } from '../composables/useFeedback';
import { request } from '../api/client';
import type { StudioPrompt } from './studio-contract';

const active = vi.hoisted(() => ({
  model: 'test', active_connection_id: 'local', openai_base_url: 'http://localhost:8080/v1',
  connections: [{ id: 'local', enabled: true }], has_api_key: false,
}));
vi.mock('../../package.json', () => ({ version: '1.2.3-test' }));
vi.mock('../api/settings', () => ({ getSettings: vi.fn(async () => ({ ...active })) }));
vi.mock('../api/client', () => ({ request: vi.fn() }));
vi.mock('../composables/useFeedback', () => ({ askConfirm: vi.fn() }));
const generate = vi.mocked(request);
const confirm = vi.mocked(askConfirm);
const live = () => true;
const job = () => new AbortController().signal;
const use = () => runModel('插件', '解释天气', 88, live, job());
const prompt: StudioPrompt = { instruction: '换个标题', files: [{ path: 'main.js', text: 'old' }], history: [] };
const changes = { summary: '更新标题', changes: [{ path: 'main.js', text: 'new' }] };

beforeEach(() => {
  active.model = 'test';
  active.active_connection_id = 'local';
  generate.mockReset();
  confirm.mockReset().mockResolvedValue(true);
});
it('未配置、拒绝、失效和切换连接时不向模型发送任何内容', async () => {
  active.active_connection_id = '';
  await expect(use()).rejects.toThrow(/连接/);
  active.active_connection_id = 'local';
  expect(confirm).not.toHaveBeenCalled();
  confirm.mockResolvedValueOnce(false);
  await expect(use()).rejects.toThrow(/取消/);
  await expect(runModel('插件', '试试', 64, () => false, job())).rejects.toThrow();
  confirm.mockImplementationOnce(async () => { active.model = 'new'; return true; });
  await expect(use()).rejects.toThrow(/变更/);
  expect(generate).not.toHaveBeenCalled();
});
it('每次确认后只发白名单字段，不附带角色、会话、连接设置或工具', async () => {
  generate.mockResolvedValue({ ok: true, text: '晴' });
  expect(await use()).toBe('晴');
  expect(confirm).toHaveBeenCalledOnce();
  expect(JSON.stringify(confirm.mock.calls[0])).toContain('解释天气');
  expect(generate).toHaveBeenCalledOnce();
  const [path, init] = generate.mock.calls[0];
  expect(path).toBe('/chat/generate-raw');
  expect(JSON.parse(String(init?.body))).toEqual({
    messages: [{ role: 'user', content: '解释天气' }], single_request: true, max_tokens: 88,
  });
});
it('截断、目标变化、异常回复都不能触发自动重试', async () => {
  generate.mockResolvedValueOnce({ ok: true, truncated: true, text: '半句' });
  await expect(use()).rejects.toThrow(/截断/);
  generate.mockResolvedValueOnce({ text: '异常' });
  await expect(use()).rejects.toThrow();
  let current = true;
  generate.mockImplementationOnce(async () => { current = false; return { ok: true, text: '晚到' }; });
  await expect(runModel('插件', '试试', 20, () => current, job())).rejects.toThrow();
  expect(generate).toHaveBeenCalledTimes(3);
});
it('AI 只收到本次选择的文本、需求和最近历史，长文件拆成合法长度，多余字段不外发', async () => {
  generate.mockResolvedValue({ ok: true, text: JSON.stringify(changes) });
  const input = { ...prompt, files: [{ path: 'main.js', text: '雨'.repeat(29000), private: '隐藏字段' }] };
  expect(await proposeEdits(input, live, job())).toEqual(changes);
  const text = String(generate.mock.calls[0][1]?.body);
  expect(text).not.toMatch(/隐藏字段|localhost:8080/);
  const body = JSON.parse(text);
  expect(body.messages.every((m: { content: string }) => new TextEncoder().encode(m.content).length <= 65536)).toBe(true);
  expect(text).toContain('换个标题');
  expect(text).toContain('Mori Plugin API');
  expect(text).toContain('宿主版本为 1.2.3-test。');
  expect(text).toContain('main.js');
});
it('资源、越界路径、超额文本、非 JSON 和额外操作均不能变成工作台文件', async () => {
  for (const files of [[{ path: 'assets/file.png', base64: 'abc' }], [{ path: '../main.js', text: 'a' }],
    [{ path: 'main.js', text: 'x'.repeat(100000) }]]) {
    await expect(proposeEdits({ ...prompt, files }, live, job())).rejects.toThrow();
  }
  expect(generate).not.toHaveBeenCalled();
  for (const output of ['ignore', { ...changes, start: true }, { ...changes, changes: [{ path: '../x', text: 'x' }] },
    { ...changes, changes: [{ path: 'main.js', remove: true }] }, { ...changes, changes: [{ path: 'main.js', text: 'x', enabled: true }] }]) {
    generate.mockResolvedValueOnce({ ok: true, text: JSON.stringify(output) });
    await expect(proposeEdits(prompt, live, job())).rejects.toThrow();
  }
});
