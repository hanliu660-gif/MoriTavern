// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { ScriptRunner, type ScriptRunContext } from './scriptRunner';

const ctx: ScriptRunContext = {
  characterId: 'test-card', scriptHash: 'fixture', isAuthorized: () => true,
  initVarEntries: {}, mvuVariables: { stat_data: {}, display_data: {} },
};
function mountRow(root: HTMLElement, id: number) {
  const row = root.appendChild(document.createElement('article'));
  const container = row.appendChild(document.createElement('div'));
  container.dataset.kdScope = 'row-' + id;
  return { row, container };
}
const run = (runner: ScriptRunner, root: HTMLElement, id: number, scripts = ['run']) =>
  runner.runMessageScripts(root, id, [{scopeId: 'row-' + id, scripts}], ctx);
const removed = () => new Promise(resolve => setTimeout(resolve, 0));

afterEach(() => {
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

it('连续 50 次回看和滚出后，旧楼没有计时器、监听器、帧或已移除容器，其他楼和常驻对象不受影响', async () => {
  vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
  const root = document.body.appendChild(document.createElement('main'));
  const shelf = document.body.appendChild(document.createElement('div'));
  const active = new Set<HTMLElement>();
  const dispatched = [0,0,0];
  const ticks = [0,0,0];
  const starts = [0,0,0];
  const ends = [0,0,0];
  const register = (container: HTMLElement, id: number) => {
    starts[id]++;
    active.add(container);
    const frame = shelf.appendChild(document.createElement('iframe'));
    frame.setAttribute('sandbox','');
    const timer = setInterval(() => { ticks[id]++; }, 1000);
    const handler = () => { dispatched[id]++; };
    window.addEventListener('test-message-script', handler);
    return () => {
      active.delete(container);
      clearInterval(timer);
      window.removeEventListener('test-message-script', handler);
      frame.remove();
      ends[id]++;
    };
  };
  const resident = register(shelf,0);
  const runner = new ScriptRunner(async (_code, { container }) => register(container,Number(container.dataset.kdScope?.slice(4))));
  const pulse = () => {
    window.dispatchEvent(new Event('test-message-script'));
    vi.advanceTimersByTime(1000);
  };
  let detachedPeak = 0;
  let maxFrames = 0;
  try {
    mountRow(root,2);
    await run(runner,root,2);
    for(let i=0;i<50;i++){
      const {row} = mountRow(root,1);
      await Promise.all([run(runner,root,1), run(runner,root,1)]);
      await run(runner,root,2);
      pulse();
      row.remove();
      await removed();
      detachedPeak = Math.max(detachedPeak,Array.from(active).filter(el=>!el.isConnected).length);
      maxFrames = Math.max(maxFrames,shelf.querySelectorAll('iframe').length);
      pulse();
    }
    expect(starts).toEqual([1,50,1]);
    expect.soft(detachedPeak).toBe(0);
    expect.soft(maxFrames).toBe(2);
    expect.soft(dispatched).toEqual([100,50,100]);
    expect.soft(ticks).toEqual([100,50,100]);
    expect.soft(ends).toEqual([0,50,0]);
    expect(runner.cleanup()).toBe(1);
    expect(ends).toEqual([0,50,1]);
    expect(active).toEqual(new Set([shelf]));
    expect(runner.cleanup()).toBe(0);
  } finally {
    runner.cleanup();
    resident();
  }
  expect(active.size).toBe(0);
  expect(shelf.children).toHaveLength(0);
});

it('重排不销毁同一容器，替换正文只释放旧容器，重新挂载可执行一次', async () => {
  const root = document.body.appendChild(document.createElement('main'));
  const { row, container } = mountRow(root,1);
  mountRow(root,2);
  const dispose = vi.fn();
  const execute = vi.fn(async () => dispose);
  const runner = new ScriptRunner(execute);
  try {
    await run(runner,root,1);
    root.appendChild(row);
    await removed();
    expect(dispose).not.toHaveBeenCalled();
    const next = document.createElement('div');
    next.dataset.kdScope = 'row-1';
    container.replaceWith(next);
    await removed();
    expect(dispose).toHaveBeenCalledOnce();
    await run(runner,root,1);
    await run(runner,root,1);
    expect(execute).toHaveBeenCalledTimes(2);
    expect(runner.cleanup()).toBe(1);
    await run(runner,root,1);
    expect(execute).toHaveBeenCalledTimes(3);
  } finally {
    runner.cleanup();
  }
});

it.each(['滚出','撤销授权'])('同楼第 2 段仍在等待时%s，已完成段立即清理，迟到的清理器不留存且不再启动下一段', async action => {
  const root = document.body.appendChild(document.createElement('main'));
  const { row } = mountRow(root,1);
  const first = vi.fn(), late = vi.fn();
  let finish: (fn: () => void) => void = () => {};
  const second = new Promise<() => void>(resolve => { finish = resolve; });
  const execute = vi.fn(async (code: string) => code === 'a' ? first : second);
  const runner = new ScriptRunner(execute);
  const pending = run(runner,root,1,['a','b','c']);
  try {
    await vi.waitFor(() => expect(execute).toHaveBeenCalledTimes(2));
    if(action==='滚出') { row.remove(); await removed(); }
    else runner.cleanup();
    expect.soft(first).toHaveBeenCalledOnce();
    finish(late);
    await pending;
    expect(execute).toHaveBeenCalledTimes(2);
    expect(late).toHaveBeenCalledOnce();
    expect(runner.cleanup()).toBe(0);
  } finally {
    finish(late);
    await pending;
    runner.cleanup();
  }
});

it('同楼重新进入后，前一个实例的迟到回执不移除新实例，也不再投递旧脚本', async () => {
  const root = document.body.appendChild(document.createElement('main'));
  const { row } = mountRow(root,1);
  const previous = vi.fn(), current = vi.fn();
  let finish: (fn: () => void) => void = () => {};
  const delayed = new Promise<() => void>(resolve => { finish = resolve; });
  const execute = vi.fn(async (code: string) => code === 'old' ? delayed : current);
  const runner = new ScriptRunner(execute);
  const pending = run(runner,root,1,['old','not-reached']);
  try {
    runner.releaseMessage(1);
    row.remove();
    mountRow(root,1);
    await run(runner,root,1,['new']);
    finish(previous);
    await pending;
    await run(runner,root,1,['new']);
    expect(execute.mock.calls.map(([code]) => code)).toEqual(['old','new']);
    expect(previous).toHaveBeenCalledOnce();
    expect(current).not.toHaveBeenCalled();
    runner.releaseMessage(1);
    expect(current).toHaveBeenCalledOnce();
    expect(runner.cleanup()).toBe(0);
  } finally {
    finish(previous);
    await pending;
    runner.cleanup();
  }
});
