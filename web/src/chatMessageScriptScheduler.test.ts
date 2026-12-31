// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { ScriptRunner } from './scriptRunner';
import { executeCurrentMessageScripts } from './chatMessageScriptScheduler';

const assistantMessage = {
  id: 42,
  role: 'assistant' as const,
  content: '正文',
  extra: {},
};

function createHarness(authorized = true) {
  const root = document.createElement('div');
  const runMessageScripts = vi.fn().mockResolvedValue(undefined);
  const options = {
    renderHtml: true,
    authorized,
    scripts: [{ id: 'script-1' }],
    messages: [assistantMessage],
    characterId: 'character-a',
    scriptHash: 'hash-a',
    initVarEntries: {},
    mvuVariables: { stat_data: {}, display_data: {} },
    isAuthorized: vi.fn(() => authorized),
    // 返回类型与 src options 契约对齐(() => HTMLElement | null):
    // 不标注时 vi.fn(() => root) 推导为 () => HTMLElement,测试覆写返回 null 会报错
    getScrollArea: vi.fn((): HTMLElement | null => root),
    afterRender: vi.fn().mockResolvedValue(undefined),
    renderText: vi.fn(() => '渲染正文'),
    depthOf: vi.fn((_m: unknown, i: number, total: number) => total - 1 - i),
    renderScripts: vi.fn(() => ({ blocks: [{ scopeId: 'scope-a', scripts: ['work()'] }] })),
    runMessageScripts,
  };
  return { options, root, runMessageScripts };
}

describe('executeCurrentMessageScripts', () => {
  it('首次挂载时已有 assistant 消息也会执行脚本', async () => {
    const { options, root, runMessageScripts } = createHarness();

    await executeCurrentMessageScripts(options);

    expect(options.afterRender).toHaveBeenCalledOnce();
    expect(runMessageScripts).toHaveBeenCalledOnce();
    expect(runMessageScripts).toHaveBeenCalledWith(
      root,
      42,
      [{ scopeId: 'scope-a', scripts: ['work()'] }],
      expect.objectContaining({ characterId: 'character-a', scriptHash: 'hash-a' }),
    );
    // 实跑问题 7 R2 + CARD-B1:调度器把真实楼层深度与 framePages=true 传给 renderScripts
    expect(options.renderScripts).toHaveBeenCalledWith('渲染正文', options.scripts, 'msg-42', 0, true);
  });

  it('未授权时跳过,授权 false -> true 后补执行已有消息', async () => {
    const { options, runMessageScripts } = createHarness(false);

    await executeCurrentMessageScripts(options);
    expect(runMessageScripts).not.toHaveBeenCalled();

    options.authorized = true;
    options.isAuthorized = vi.fn(() => true);
    await executeCurrentMessageScripts(options);

    expect(runMessageScripts).toHaveBeenCalledOnce();
  });

  it('渲染后滚动容器仍不存在时安全跳过', async () => {
    const { options, runMessageScripts } = createHarness();
    options.getScrollArea = vi.fn(() => null);

    await executeCurrentMessageScripts(options);

    expect(runMessageScripts).not.toHaveBeenCalled();
  });
});

function mountRow(root: HTMLElement, index: number, scoped = true) {
  const element = root.appendChild(document.createElement('div'));
  if (scoped) element.appendChild(document.createElement('div')).dataset.kdScope = 'scope-a';
  return { id: index + 1, index, element };
}
const history = (count: number) => Array.from({ length: count }, (_, index) => ({ ...assistantMessage, id: index + 1 }));

describe('虚拟行脚本', () => {
  it('虚拟行脚本只处理已挂载的脚本容器，离屏、延迟、被替换的消息不重算正文', async () => {
    const { options, root, runMessageScripts } = createHarness();
    options.messages = history(4096);
    const removed = mountRow(root, 4);
    const deferred = mountRow(root, 500, false);
    const stale = { ...mountRow(root, 1200), id: 8 };
    const mounted = mountRow(root, 4088);
    removed.element.remove();
    const mountedRows = () => [removed, deferred, stale, mounted];
    await executeCurrentMessageScripts({ ...options, mountedRows });
    expect(options.renderText).toHaveBeenCalledTimes(1);
    expect(options.renderScripts).toHaveBeenCalledWith('渲染正文', options.scripts, 'msg-4089', 7, true);
    expect(runMessageScripts).toHaveBeenCalledOnce();
  });

  it.each(['撤销授权', '切换会话'])('虚拟行脚本等待期间%s，停止处理剩余行', async (action) => {
    const { options, root, runMessageScripts } = createHarness();
    options.messages = history(2);
    const mountedRows = () => [mountRow(root, 0), mountRow(root, 1)];
    runMessageScripts.mockImplementationOnce(async () => {
      if (action === '切换会话') options.getScrollArea.mockReturnValue(document.createElement('div'));
      else options.isAuthorized.mockReturnValue(false);
    });
    await executeCurrentMessageScripts({ ...options, mountedRows });
    expect(runMessageScripts).toHaveBeenCalledOnce();
    expect(options.renderText).toHaveBeenCalledOnce();
  });

  it('虚拟行脚本不重复注册同一容器，滚出即释放旧容器，回看重建后恰好再执行一次', async () => {
    const { options, root } = createHarness();
    options.messages = history(1);
    const dispose = vi.fn();
    const execute = vi.fn(async () => dispose);
    const runner = new ScriptRunner(execute);
    let row = mountRow(root, 0);
    const run = () => executeCurrentMessageScripts({
      ...options, mountedRows: () => [row], runMessageScripts: runner.runMessageScripts.bind(runner),
    });
    await Promise.all([run(), run()]);
    expect(execute).toHaveBeenCalledOnce();
    row.element.remove();
    await vi.waitFor(() => expect(dispose).toHaveBeenCalledOnce());
    expect(runner.cleanup()).toBe(0);
    row = mountRow(root, 0);
    await run();
    await run();
    expect(execute).toHaveBeenCalledTimes(2);
    expect(runner.cleanup()).toBe(1);
    expect(dispose).toHaveBeenCalledTimes(2);
    expect(runner.cleanup()).toBe(0);
  });
});

it('消息脚本交还周期资源后，回收同时移走帧、计时器和事件，重复回收不留活动对象', async () => {
  vi.useFakeTimers();
  const { options, root } = createHarness();
  options.messages = history(1);
  const row = mountRow(root, 0);
  const tick = vi.fn();
  const listener = vi.fn();
  const runner = new ScriptRunner(async () => {
    const frame = root.appendChild(document.createElement('iframe'));
    frame.setAttribute('sandbox', '');
    const timer = setInterval(tick, 500);
    root.addEventListener('test-mori-resources', listener);
    return () => {
      frame.remove();
      clearInterval(timer);
      root.removeEventListener('test-mori-resources', listener);
    };
  });
  const event = () => root.dispatchEvent(new Event('test-mori-resources'));
  try {
    const run = () => executeCurrentMessageScripts({
      ...options, mountedRows: () => [row], runMessageScripts: runner.runMessageScripts.bind(runner),
    });
    await run();
    await run();
    event();
    vi.advanceTimersByTime(500);
    expect(tick).toHaveBeenCalledOnce();
    expect(listener).toHaveBeenCalledOnce();
    expect(root.querySelectorAll('iframe')).toHaveLength(1);
    expect(runner.cleanup()).toBe(1);
    event();
    vi.advanceTimersByTime(5000);
    expect(tick).toHaveBeenCalledOnce();
    expect(listener).toHaveBeenCalledOnce();
    expect(root.querySelectorAll('iframe')).toHaveLength(0);
    expect(runner.cleanup()).toBe(0);
  } finally {
    runner.cleanup();
    vi.useRealTimers();
  }
});
