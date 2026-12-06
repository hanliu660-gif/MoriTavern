import { describe, expect, it } from 'vitest';
import {
  buildRedactedPayload,
  isWorldbookBlock,
  redactSecrets,
  summarizeInspectorBlocks,
  type InspectorBlock,
} from '../promptInspector';

describe('promptInspector', () => {
  it('redacts secret keys and inline API keys recursively', () => {
    const dirty = {
      api_key: 'sk-1234567890abcdef',
      nested: {
        authorization: 'Bearer secret_token_12345',
        note: 'do not leak AIzaSyA1234567890abcdef1234 or sk-live99887766',
      },
      safe: '林间守夜人',
    };
    const clean = redactSecrets(dirty);
    expect(clean.api_key).toBe('[REDACTED]');
    expect(clean.nested.authorization).toBe('[REDACTED]');
    expect(clean.nested.note).not.toContain('AIzaSy');
    expect(clean.nested.note).not.toContain('sk-live');
    expect(clean.safe).toBe('林间守夜人');
  });

  it('summarizes roles, tokens, and worldbook hits', () => {
    const blocks: InspectorBlock[] = [
      { index: 0, role: 'system', sourceId: 'main', sourceName: '主提示词', kind: 'preset', content: 'abc', tokens: 10 },
      { index: 1, role: 'system', sourceId: 'wb_1', sourceName: '世界书 · 潮汐书屋', kind: 'worldbook', content: 'defgh', tokens: 25 },
      { index: 2, role: 'user', sourceId: 'msg_1', sourceName: '历史消息', kind: 'chat_history', content: 'hi', tokens: 5 },
    ];
    expect(isWorldbookBlock(blocks[1])).toBe(true);
    expect(isWorldbookBlock(blocks[2])).toBe(false);
    const s = summarizeInspectorBlocks(blocks);
    expect(s.totalBlocks).toBe(3);
    expect(s.totalTokens).toBe(40);
    expect(s.byRole).toEqual({ system: 2, user: 1 });
    expect(s.worldbookHits).toHaveLength(1);

    const payload = buildRedactedPayload({
      mode: 'st_preset',
      presetName: '测试预设',
      blocks,
      mvuVars: { api_key: 'sk-should-hide', hp: 100 },
    });
    expect((payload.mvu_vars as Record<string, unknown>).api_key).toBe('[REDACTED]');
    expect((payload.mvu_vars as Record<string, unknown>).hp).toBe(100);
  });
});
