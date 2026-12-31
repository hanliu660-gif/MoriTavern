import { describe, it, expect, vi, beforeEach } from 'vitest';
import * as client from './client';
import { getRegexScripts, saveRegexScripts } from './settings';
import { checkedRegexScripts } from './regexResponse';
import {
  listPresets,
  importPresetFile,
  getActivePresetRegexScripts,
  activatePreset,
  applyPresetSampling,
  previewPresetMessages,
  getAuthorNote,
  saveAuthorNote,
} from './presets';

describe('api/presets', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('全局与预设正则拒绝未确认、损坏或统计不一致的回执', async () => {
    const request = vi.spyOn(client, 'request');
    for (const response of [
      { ok: false, scripts: [], count: 0, skipped: 0 }, { ok: true, scripts: [{}], count: 1, skipped: 0 }, {},
    ]) {
      request.mockResolvedValue(response);
      await expect(getActivePresetRegexScripts('a')).rejects.toThrow();
      await expect(getRegexScripts()).rejects.toThrow();
      await expect(saveRegexScripts([])).rejects.toThrow();
    }
    request.mockResolvedValue({ ok: true, scripts: [], count: 2, skipped: 0 });
    await expect(saveRegexScripts([])).rejects.toThrow();
    const rule = { id: '', script_name: '', find_regex: 'a', replace_string: '', enabled: true, markdown_only: false };
    expect(checkedRegexScripts({ ok: true, scripts: [rule] })).toEqual([rule]);
    request.mockResolvedValue({ ok: true, scripts: [], count: 0, skipped: 0 });
    expect(await getRegexScripts()).toEqual([]);
    expect(await getActivePresetRegexScripts('a')).toEqual([]);
    expect(await saveRegexScripts([])).toEqual({ scripts: [], count: 0, skipped: 0 });
  });

  it('预设回执不完整或切换对象不同时不声称已启用', async () => {
    const request = vi.spyOn(client, 'request');
    const send = vi.spyOn(client, 'authorizedFetch');
    const file = new File(['{}'], 'preset.json', { type: 'application/json' });
    const preset = { id: 'first', name: '一', document: { prompts: [] } };
    for (const invalid of [{}, { ok: false, preset, presets: [] }, { ok: true, preset, presets: [], active_id: 'second' }]) {
      request.mockResolvedValueOnce(invalid);
      send.mockResolvedValueOnce(Response.json(invalid));
      await expect(activatePreset('first')).rejects.toThrow();
      await expect(importPresetFile(file, { activate: true })).rejects.toThrow();
    }
  });

  it('拒绝未确认或不完整的采样同步回执', async () => {
    const request = vi.spyOn(client, 'request');
    for (const response of [
      { ok: false, applied: ['temperature'], settings: {} },
      { ok: true, applied: ['temperature'], settings: {} },
      { ok: true, applied: [1] },
    ]) {
      request.mockResolvedValueOnce(response);
      await expect(applyPresetSampling('p-1')).rejects.toThrow('未确认');
    }
  });

  it('fetches presets list, activates preset, applies sampling, and previews messages', async () => {
    const spy = vi.spyOn(client, 'request').mockResolvedValue({ ok: true, presets: [], active_id: null });
    await listPresets();
    expect(spy).toHaveBeenCalledWith('/presets');

    spy.mockResolvedValueOnce({
      ok: true, preset: { id: 'p-1', name: '方案一', document: { prompts: [] } }, presets: [],
      config: { mode: 'st_preset', st_preset: { prompts: [] }, active_preset_id: 'p-1' },
    });
    await activatePreset('p-1');
    expect(spy).toHaveBeenCalledWith('/presets/p-1/activate', { method: 'POST' });

    spy.mockResolvedValueOnce({
      ok: true, applied: ['max_context_tokens'],
      settings: { default_temperature: 0.8, default_top_p: 0.9, default_max_tokens: 4096, max_context_tokens: 2097152 },
    });
    await applyPresetSampling('p-1');
    expect(spy).toHaveBeenCalledWith('/presets/p-1/apply-sampling', { method: 'POST' });

    await previewPresetMessages({ sessionId: 's1', characterId: 'c1', presetId: 'p-1' });
    expect(spy).toHaveBeenCalledWith('/presets/preview?session_id=s1&character_id=c1&preset_id=p-1');
  });

  it('loads and saves session author note', async () => {
    const note = {
      enabled: true,
      content: '保持冷峻文风',
      depth: 2,
      role: 'system' as const,
      interval: 1,
      position: 'in_chat' as const,
    };
    const spy = vi.spyOn(client, 'request').mockResolvedValue({ ok: true, author_note: note });
    const loaded = await getAuthorNote('sess-1');
    expect(loaded.content).toBe('保持冷峻文风');
    expect(spy).toHaveBeenCalledWith('/chat/sessions/sess-1/author-note');

    const saved = await saveAuthorNote('sess-1', note);
    expect(saved.depth).toBe(2);
    expect(spy).toHaveBeenCalledWith('/chat/sessions/sess-1/author-note', {
      method: 'PUT',
      body: JSON.stringify({ author_note: note }),
    });
  });
});
