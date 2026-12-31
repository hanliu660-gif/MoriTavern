import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchHistory } from './sessions';
import {
  countTokens,
  getGlobalTotalTokens,
  getModel,
  getPromptInject,
  getPromptPreview,
  getSessionTotalTokens,
  listModels,
  refreshModels,
  settingsInfo,
} from './settings';
import { resetApiTokenForTest } from './client';

describe('settings API', () => {
  beforeEach(() => {
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  it('GET /settings/prompt-preview:携带 session/character 查询参数', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true, note: '', layers: [], warnings: [] }), { status: 200 }));

    const got = await getPromptPreview('s1', 'c1');
    expect(got.ok).toBe(true);
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/settings/prompt-preview?session_id=s1&character_id=c1');
  });

  it('不传参数时裸路径(旧行为不变)', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true, note: '', layers: [], warnings: [] }), { status: 200 }));

    await getPromptPreview();
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/settings/prompt-preview');
  });
});

// 形状闸门(批次 1):这些封装在 `request<T>()` 后直接解构属性,形状不对会把
// undefined 带进设置页/Token 统计(报错点远离真正原因)。
describe('settings API 形状闸门', () => {
  function mock(body: unknown): void {
    resetApiTokenForTest();
    const spy = vi.spyOn(globalThis, 'fetch');
    spy.mockReset();
    spy.mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }));
    spy.mockResolvedValueOnce(new Response(JSON.stringify(body), { status: 200 }));
  }

  beforeEach(() => {
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  it('getModel 缺 model 字符串时透出服务端 error 原文', async () => {
    mock({ error: '连接器未就绪' });
    await expect(getModel()).rejects.toThrow('连接器未就绪');
  });

  it('getModel 缺字段且无原文时抛「模型信息响应格式异常」', async () => {
    mock({ models: [] });
    await expect(getModel()).rejects.toThrow('模型信息响应格式异常');
  });

  it('listModels 缺 models 数组时抛错', async () => {
    mock({ models: 'gpt-4o' });
    await expect(listModels()).rejects.toThrow('模型列表响应格式异常');
  });

  it('refreshModels 缺 models 数组时抛错', async () => {
    mock({ ok: true });
    await expect(refreshModels()).rejects.toThrow('模型列表响应格式异常');
  });

  it('settingsInfo 返回非对象时抛错', async () => {
    mock([]);
    await expect(settingsInfo()).rejects.toThrow('连接器信息响应格式异常');
  });

  it('getPromptInject 缺 config 对象时抛错', async () => {
    mock({ ok: true });
    await expect(getPromptInject()).rejects.toThrow('预设配置响应格式异常');
  });

  it('计数仅传必需原文和推理、工具调用，保留模型与原始消息不变', async () => {
    mock({ total: 42 });
    const calls = [{ id: 'one', name: 'sample', arguments: '{}' }];
    const input = [
      { role: 'user', content: '问题', content_display: '问题', created_at: '本地' },
      { role: 'assistant', content: '{{char}}', reasoning_content: '思考', tool_calls: calls,
        content_display: '角色', extra: { swipes: ['很长的旧文本'] } },
    ];
    await expect(countTokens(input, 'demo')).resolves.toBe(42);
    const request = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(JSON.parse(String(request[1]?.body))).toEqual({
      messages: [
        { role: 'user', content: '问题' },
        { role: 'assistant', content: '{{char}}', reasoning_content: '思考', tool_calls: calls },
      ],
      model: 'demo',
    });
    expect(input[1].content_display).toBe('角色');
    expect(input[1].extra?.swipes).toEqual(['很长的旧文本']);
  });

  it('countTokens 缺 total 数字时抛错(字符串数字也不认,避免隐式算术错误)', async () => {
    mock({ total: '42' });
    await expect(countTokens([{ role: 'user', content: 'x' }])).rejects.toThrow(
      'Token 计数响应格式异常',
    );
  });

  it('getSessionTotalTokens / getGlobalTotalTokens 缺 total_tokens 时抛错', async () => {
    mock({ total: 1 });
    await expect(getSessionTotalTokens('s1')).rejects.toThrow('会话 Token 累计响应格式异常');
    mock({});
    await expect(getGlobalTotalTokens()).rejects.toThrow('全局 Token 累计响应格式异常');
  });

  it('合法形状原样通过(不误伤正常响应)', async () => {
    mock({ model: 'mock-demo' });
    await expect(getModel()).resolves.toBe('mock-demo');
    mock({ models: ['a', 'b'] });
    await expect(listModels()).resolves.toEqual(['a', 'b']);
    mock({ total: 0 });
    await expect(countTokens([])).resolves.toBe(0);
  });
});

describe('历史计数快照', () => {
  beforeEach(() => {
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  function serve(...responses: [number, unknown][]) {
    const stub = vi.spyOn(globalThis, 'fetch');
    for (const [status, body] of [[200, { token: 't' }], ...responses] as [number, unknown][]) {
      stub.mockResolvedValueOnce(new Response(JSON.stringify(body), { status }));
    }
    return (n: number) => JSON.parse(String(stub.mock.calls[n]?.[1]?.body));
  }
  const snapshot = '0123456789abcdef';
  const first = { role: 'assistant', content: '原文', content_display: '显示', extra: { swipes: ['长文本'] } };

  it('精简历史首次只发版本和会话，复用或旧服务均发送消息原文', async () => {
    const body = serve([200, { messages: [first], count_snapshot: snapshot }], [200, { total: 4 }], [200, { total: 5 }]);
    const messages = await fetchHistory('a');
    expect(await countTokens(messages, 'demo')).toBe(4);
    expect(body(2)).toEqual({ history: { session_id: 'a', snapshot }, model: 'demo' });
    expect(await countTokens(messages)).toBe(5);
    expect(body(3)).toEqual({ messages: [{ role: first.role, content: first.content }] });
  });

  it('另一窗口改了历史时，回退到当前页面实际载入的消息，保留模型选择', async () => {
    const body = serve([200, { messages: [first], count_snapshot: snapshot }], [409, {}], [200, { total: 6 }]);
    const messages = await fetchHistory('a');
    expect(await countTokens(messages, 'demo')).toBe(6);
    expect(body(2)).toEqual({ history: { session_id: 'a', snapshot }, model: 'demo' });
    expect(body(3)).toEqual({ messages: [{ role: first.role, content: first.content }], model: 'demo' });
  });

  it('原地改写、工具和推理内容绕开版本引用，两个交错会话各算各的消息', async () => {
    const payload = { messages: [first], count_snapshot: snapshot };
    const body = serve([200, payload], [200, payload], [200, { total: 7 }], [200, { total: 8 }]);
    const a = await fetchHistory('a');
    const b = await fetchHistory('b');
    a[0].content = '改变';
    Object.assign(b[0], { reasoning_content: '思考', tool_calls: [{ name: '样例' }] });
    expect(await countTokens(b)).toBe(7);
    expect(await countTokens(a)).toBe(8);
    expect(body(3).messages[0]).toMatchObject({ reasoning_content: '思考', tool_calls: [{ name: '样例' }] });
    expect(body(4)).toEqual({ messages: [{ role: first.role, content: '改变' }] });
  });

  it('版本请求遇到内部故障不重复上传整段历史', async () => {
    serve([200, { messages: [first], count_snapshot: snapshot }], [500, {}]);
    const messages = await fetchHistory('a');
    await expect(countTokens(messages)).rejects.toMatchObject({ status: 500 });
    expect(globalThis.fetch).toHaveBeenCalledTimes(3);
  });
});
