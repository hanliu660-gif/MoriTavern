import { describe, expect, it } from 'vitest';
import { isJsonlChatText } from './sessions';

describe('isJsonlChatText (SillyTavern .jsonl 识别)', () => {
  it('按扩展名识别 .jsonl / .ndjson', () => {
    expect(isJsonlChatText('[]', 'chat-1.jsonl')).toBe(true);
    expect(isJsonlChatText('[]', 'EXPORT.NDJSON')).toBe(true);
  });

  it('按内容识别标准多行 ST .jsonl（header + messages）', () => {
    const sample = [
      JSON.stringify({ user_name: '千夏', character_name: '矢车菊', chat_metadata: {} }),
      JSON.stringify({ name: '矢车菊', is_user: false, mes: '你好', swipes: ['你好', '嗨'], swipe_id: 0 }),
    ].join('\n');
    expect(isJsonlChatText(sample, 'chat.txt')).toBe(true);
  });

  it('不把普通 JSON 数组或 {messages:[...]} 误判为 jsonl', () => {
    expect(isJsonlChatText('[{"role":"user","content":"hi"}]', 'chat.json')).toBe(false);
    expect(isJsonlChatText('{"session_id":"s1","messages":[]}', 'chat.json')).toBe(false);
  });
});
