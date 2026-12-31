import { expect, it, vi } from 'vitest';
import { canReplaceGreeting } from './chatGreeting';
import { regreetSession } from '../api/sessions';
import { request } from '../api/client';

vi.mock('../api/client', () => ({ request: vi.fn() }));

it('空会话及未修改的开场允许原地更换，带有额外用户资料的首条只可另开', () => {
  const original = { id: 7, role: 'assistant' as const, content: ' {{char}} ', content_display: '甲', extra: { first_mes: true } };
  const choices = [' {{char}} '];
  expect(canReplaceGreeting([], choices)).toBe(true);
  expect(canReplaceGreeting([original], choices)).toBe(true);
  expect(canReplaceGreeting([original], ['{{char}}'])).toBe(false);
  expect(canReplaceGreeting([{ ...original, extra: { ...original.extra, file: '附件' } }], choices)).toBe(false);
  expect(canReplaceGreeting([{ ...original, streaming: true }], choices)).toBe(false);
  expect(canReplaceGreeting([{ ...original, id: -2 }], choices)).toBe(false);
  expect(canReplaceGreeting([{ ...original, content: '甲' }], choices)).toBe(false);
});

it.each([null, 17])('原地切换只发送角色、原会话消息状态与新开场，末条编号 %s', async id => {
  const guard = { expected_character_id: 'role', expected_message_count: id === null ? 0 : 1, expected_last_message_id: id };
  vi.mocked(request).mockResolvedValueOnce({ ok: true });
  await regreetSession('a/b', 2, guard);
  expect(request).toHaveBeenLastCalledWith('/chat/sessions/a%2Fb/regreet', {
    method: 'POST', body: JSON.stringify({ greeting_index: 2, ...guard }),
  });
});
