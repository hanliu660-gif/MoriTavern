import { describe, it, expect, vi, beforeEach } from 'vitest';
import * as client from './client';
import {
  listPresets,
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

  it('fetches presets list, activates preset, applies sampling, and previews messages', async () => {
    const spy = vi.spyOn(client, 'request').mockResolvedValue({ ok: true, presets: [], active_id: null });
    await listPresets();
    expect(spy).toHaveBeenCalledWith('/api/presets');

    await activatePreset('p-1');
    expect(spy).toHaveBeenCalledWith('/api/presets/p-1/activate', { method: 'POST' });

    await applyPresetSampling('p-1');
    expect(spy).toHaveBeenCalledWith('/api/presets/p-1/apply-sampling', { method: 'POST' });

    await previewPresetMessages({ sessionId: 's1', characterId: 'c1', presetId: 'p-1' });
    expect(spy).toHaveBeenCalledWith('/api/presets/preview?session_id=s1&character_id=c1&preset_id=p-1');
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
    expect(spy).toHaveBeenCalledWith('/api/chat/sessions/sess-1/author-note');

    const saved = await saveAuthorNote('sess-1', note);
    expect(saved.depth).toBe(2);
    expect(spy).toHaveBeenCalledWith('/api/chat/sessions/sess-1/author-note', {
      method: 'PUT',
      body: JSON.stringify({ author_note: note }),
    });
  });
});
