import { beforeEach, expect, it, vi } from 'vitest';
import { useDraftExit } from './useDraftExit';
import { askConfirm } from './useFeedback';

vi.mock('./useFeedback', () => ({ askConfirm: vi.fn() }));
beforeEach(() => { vi.mocked(askConfirm).mockReset(); });

it('保存中不检查草稿，未改动时直接离开，取消则继续编辑', async () => {
  let busy = true;
  const dirty = vi.fn(() => false), leave = vi.fn();
  const exit = useDraftExit('角色', () => busy, dirty);
  await exit(leave);
  expect(dirty).not.toHaveBeenCalled();
  busy = false;
  await exit(leave);
  expect(leave).toHaveBeenCalledOnce();
  expect(askConfirm).not.toHaveBeenCalled();
  dirty.mockReturnValue(true);
  vi.mocked(askConfirm).mockResolvedValueOnce(false);
  await exit(leave);
  expect(askConfirm).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining('角色'), danger: true }));
  expect(leave).toHaveBeenCalledOnce();
});

it('确认中连续返回只询问一次，确认后重新检查忙碌状态，下次可正常离开', async () => {
  let busy = false;
  const leave = vi.fn();
  const exit = useDraftExit('预设', () => busy, () => true);
  vi.mocked(askConfirm).mockResolvedValue(true);
  const first = exit(leave);
  const repeated = exit(leave);
  busy = true;
  await Promise.all([first, repeated]);
  expect(askConfirm).toHaveBeenCalledOnce();
  expect(leave).not.toHaveBeenCalled();
  busy = false;
  await exit(leave);
  expect(leave).toHaveBeenCalledOnce();
});
