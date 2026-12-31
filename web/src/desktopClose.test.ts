import { describe, expect, it, vi } from 'vitest';
import { desktopCloseHandler } from './desktopClose';

function harness(active = true) {
  const editor = { value: active ? {} : undefined };
  const leaveEditor = vi.fn(async (): Promise<boolean> => false);
  const reset = vi.fn(async (): Promise<void> => {});
  const confirm = vi.fn();
  const failed = vi.fn();
  const request = desktopCloseHandler({ editor, leaveEditor }, reset, confirm, failed);
  return { editor, leaveEditor, reset, confirm, failed, request };
}

describe('窗口关闭与插件草稿', () => {
  it('无需处理草稿时立刻打开退出确认，保留原生兜底', async () => {
    const h = harness(false);
    await h.request();
    expect(h.confirm).toHaveBeenCalledOnce();
    expect(h.reset).not.toHaveBeenCalled();
    expect(h.leaveEditor).not.toHaveBeenCalled();
  });

  it('草稿提示、留在编辑器与保存失败都立即复位，重复关闭不会开第二个草稿提示', async () => {
    const h = harness();
    let finish: (ok: boolean) => void = () => {};
    h.leaveEditor.mockImplementationOnce(() => new Promise<boolean>(resolve => { finish = resolve; }));
    const first = h.request();
    expect(h.reset).toHaveBeenCalledOnce();
    await h.request();
    expect(h.reset).toHaveBeenCalledTimes(2);
    expect(h.leaveEditor).toHaveBeenCalledOnce();
    expect(h.confirm).not.toHaveBeenCalled();
    finish(false);
    await first;
    await h.request();
    expect(h.reset).toHaveBeenCalledTimes(3);
    expect(h.leaveEditor).toHaveBeenCalledTimes(2);
    expect(h.confirm).not.toHaveBeenCalled();
  });

  it('工作台异常时保留草稿，正常离开后才能打开确认', async () => {
    const h = harness();
    h.leaveEditor.mockRejectedValueOnce(new Error('模拟保存失败'));
    await h.request();
    expect(h.reset).toHaveBeenCalledOnce();
    expect(h.failed).toHaveBeenCalledOnce();
    expect(h.confirm).not.toHaveBeenCalled();
    h.leaveEditor.mockImplementationOnce(async () => { h.editor.value = undefined; return true; });
    await h.request();
    expect(h.confirm).toHaveBeenCalledOnce();
  });

  it('异步返回后已有其他编辑器时不退出，事件发送失败也不跳过本地检查', async () => {
    const h = harness();
    h.reset.mockRejectedValueOnce(new Error('模拟壳掉线'));
    h.leaveEditor.mockImplementationOnce(async () => { h.editor.value = {}; return true; });
    await h.request();
    expect(h.leaveEditor).toHaveBeenCalledOnce();
    expect(h.confirm).not.toHaveBeenCalled();
  });
});

