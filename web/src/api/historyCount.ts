// 只关联刚取回的原始数组。消息仓库会另建 UI 数组，编辑、续写和导入不会复用这个提示。
export type CountedMessage = {
  role: string;
  content: string;
  reasoning_content?: string | null;
  tool_calls?: unknown[] | null;
};

const pending = new WeakMap<CountedMessage[], { session_id: string; snapshot: string; text: string[] }>();

export function rememberHistoryCount(messages: CountedMessage[], session: string, response: unknown) {
  const snapshot = (response as { count_snapshot?: unknown })?.count_snapshot;
  if (typeof snapshot !== 'string' || !/^[0-9a-f]{16}$/.test(snapshot)) return;
  // 只保存不可变字符串的引用，数组在首次使用后即可回收。
  const text = new Array<string>(messages.length * 2);
  for (let i = 0; i < messages.length; i++) {
    text[i * 2] = messages[i].role;
    text[i * 2 + 1] = messages[i].content;
  }
  pending.set(messages, { session_id: session, snapshot, text });
}

export function takeHistoryCount(messages: CountedMessage[]) {
  const cached = pending.get(messages);
  if (!cached) return;
  pending.delete(messages);
  const { session_id, snapshot, text } = cached;
  if (text.length !== messages.length * 2) return;
  for (let i = 0; i < messages.length; i++) {
    const m = messages[i];
    if (m.reasoning_content != null || m.tool_calls != null || m.role !== text[i * 2] || m.content !== text[i * 2 + 1]) return;
  }
  return { session_id, snapshot };
}
