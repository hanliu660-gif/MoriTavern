// 全局正则库 store 回归(IMPHUB ⑥):整体读写 + 幂等加载语义(失败可重试)。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

vi.mock('../api', () => ({
  getRegexScripts: vi.fn(),
  getActivePresetRegexScripts: vi.fn(),
  saveRegexScripts: vi.fn(),
}));

import * as api from '../api';
import { useRegexScriptsStore } from './regexScripts';

const mocked = vi.mocked(api);

function script(id: string) {
  return { id, script_name: id, find_regex: id, replace_string: '', markdown_only: false, enabled: true };
}

beforeEach(() => {
  vi.clearAllMocks();
  setActivePinia(createPinia());
});

describe('regexScripts store', () => {
  it('切换时先撤下旧预设正则，失败可重新读取，过期结果不得写回', async () => {
    const store = useRegexScriptsStore();
    mocked.getActivePresetRegexScripts.mockResolvedValueOnce([script('old')]);
    await store.loadPresetRegexScripts('c1');
    expect(store.presetRegexScripts.map(s => s.id)).toEqual(['old']);
    let stale: (rows: api.RegexScript[]) => void = () => {};
    mocked.getActivePresetRegexScripts.mockImplementationOnce(() =>
      new Promise(resolve => { stale = resolve; })).mockRejectedValueOnce(new Error('断网'));
    const waiting = store.loadPresetRegexScripts('c1');
    expect(store.presetRegexStatus).toBe('loading');
    expect(store.presetRegexScripts).toEqual([]);
    await store.loadPresetRegexScripts('c2');
    expect(store.presetRegexStatus).toBe('error');
    stale([script('stale')]);
    await waiting;
    expect(store.presetRegexScripts).toEqual([]);
    expect(store.presetRegexStatus).toBe('error');
    mocked.getActivePresetRegexScripts.mockImplementationOnce(async (_character, report) => {
      report?.('新预设');
      return [script('new')];
    });
    await store.loadPresetRegexScripts('c2');
    expect(store.presetRegexStatus).toBe('ready');
    expect(store.presetRegexName).toBe('新预设');
    expect(store.presetRegexScripts.map(s => s.id)).toEqual(['new']);
  });

  it('迟到的旧失败不会清空新角色规则', async () => {
    const store = useRegexScriptsStore();
    let rejectOld: (error: Error) => void = () => {};
    mocked.getActivePresetRegexScripts.mockImplementationOnce(() => new Promise((_, reject) => { rejectOld = reject; }))
      .mockResolvedValueOnce([script('new')]);
    const old = store.loadPresetRegexScripts('a');
    await store.loadPresetRegexScripts('b');
    rejectOld(new Error('旧请求已失效'));
    await old;
    expect(store.presetRegexStatus).toBe('ready');
    expect(store.presetRegexScripts.map(s => s.id)).toEqual(['new']);
  });

  it('全局正则迟到的读取不能覆盖刚保存的启停结果', async () => {
    const store = useRegexScriptsStore();
    let release: (rows: api.RegexScript[]) => void = () => {};
    mocked.getRegexScripts.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    const read = store.loadRegexScripts();
    const saved = [{ ...script('renamed'), enabled: false }];
    mocked.saveRegexScripts.mockResolvedValueOnce({ count: 1, skipped: 0, scripts: saved });
    await store.saveRegexScripts(saved);
    release([script('old')]);
    await read;
    expect(store.regexScripts).toEqual(saved);
  });

  it('load:整体拉取并置 loaded;save:整体写后回填(含 skipped 回报)', async () => {
    mocked.getRegexScripts.mockResolvedValue([script('g1')]);
    mocked.saveRegexScripts.mockResolvedValue({ count: 2, skipped: 1, scripts: [script('g1'), script('g2')] });
    const store = useRegexScriptsStore();

    await store.loadRegexScripts();
    expect(store.regexScripts.map((s) => s.id)).toEqual(['g1']);
    expect(store.regexScriptsLoaded).toBe(true);

    const res = await store.saveRegexScripts([script('g1'), script('g2'), { bad: 1 }]);
    expect(res).toEqual({ count: 2, skipped: 1 });
    expect(store.regexScripts.map((s) => s.id)).toEqual(['g1', 'g2']);
  });

  it('ensure:已加载不重复拉取;并发调用共享同一次在飞请求', async () => {
    mocked.getRegexScripts.mockResolvedValue([script('g1')]);
    const store = useRegexScriptsStore();

    await Promise.all([store.ensureRegexScriptsLoaded(), store.ensureRegexScriptsLoaded()]);
    expect(mocked.getRegexScripts).toHaveBeenCalledTimes(1);
    await store.ensureRegexScriptsLoaded();
    expect(mocked.getRegexScripts).toHaveBeenCalledTimes(1);
  });

  it('ensure:失败不置 loaded(下次重试),且不向调用方抛错(不挡选角/渲染)', async () => {
    mocked.getRegexScripts.mockRejectedValueOnce(new Error('网络失败'));
    const store = useRegexScriptsStore();

    await expect(store.ensureRegexScriptsLoaded()).resolves.toBeUndefined();
    expect(store.regexScriptsLoaded).toBe(false);

    mocked.getRegexScripts.mockResolvedValue([script('g1')]);
    await store.ensureRegexScriptsLoaded();
    expect(store.regexScriptsLoaded).toBe(true);
    expect(store.regexScripts.map((s) => s.id)).toEqual(['g1']);
  });
});
