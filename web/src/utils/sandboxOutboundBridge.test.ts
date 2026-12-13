import { describe, expect, it } from 'vitest';
import { resolveOutboundHookReasoningEffort } from './sandboxOutboundBridge';

describe('resolveOutboundHookReasoningEffort', () => {
  it('双马尾等 fetch 钩子改写顶层 reasoning_effort 时忠实透传 low / medium / high，并将 xhigh 规范为 high', () => {
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'low' }, true)).toBe('low');
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'MEDIUM' }, true)).toBe('medium');
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'high' }, true)).toBe('high');
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'xhigh' }, true)).toBe('high');
  });

  it('同时存在 custom_include_body 与顶层占位值时优先采信 custom_include_body（对齐双马尾 forbid 4A/4H 降档）', () => {
    expect(
      resolveOutboundHookReasoningEffort(
        {
          reasoning_effort: 'min',
          custom_include_body: '{"reasoning_effort":"low"}',
        },
        true,
      ),
    ).toBe('low');

    expect(
      resolveOutboundHookReasoningEffort(
        {
          reasoning_effort: 'min',
          custom_include_body: '{"reasoning_effort":"minimal"}',
        },
        true,
      ),
    ).toBeNull();
  });

  it('fetch 钩子显式禁止思考或删除 reasoning_effort 字段时返回 null 以清空底栏残留值', () => {
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'none' }, true)).toBeNull();
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'minimal' }, true)).toBeNull();
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'min' }, true)).toBeNull();
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: '0' }, true)).toBeNull();
    expect(resolveOutboundHookReasoningEffort({}, true)).toBeNull();
  });

  it('仅 prompt 钩子未劫持 fetch 时：若未写入 reasoning_effort 则返回 undefined 保持底栏设置，写入则透传', () => {
    expect(resolveOutboundHookReasoningEffort({}, false)).toBeUndefined();
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'auto' }, false)).toBeUndefined();
    expect(resolveOutboundHookReasoningEffort({ reasoning_effort: 'medium' }, false)).toBe('medium');
  });
});
