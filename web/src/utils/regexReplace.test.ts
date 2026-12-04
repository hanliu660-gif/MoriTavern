import { describe, it, expect } from 'vitest';
import { substituteFindMacros, applyTrimStrings, expandReplaceRefs } from './regexReplace';

describe('utils/regexReplace (ST regex 5-gate helpers)', () => {
  it('handles substitute_regex modes 0 (NONE), 1 (RAW), and 2 (ESCAPED)', () => {
    const ctx = { userName: 'A.B(1)', charName: '林*晚' };
    expect(substituteFindMacros('{{user}}|{{char}}', 0, ctx)).toBe('{{user}}|{{char}}');
    expect(substituteFindMacros('{{user}}|{{char}}', 1, ctx)).toBe('A.B(1)|林*晚');
    expect(substituteFindMacros('{{user}}|{{char}}', 2, ctx)).toBe('A\\.B\\(1\\)|林\\*晚');
  });

  it('applies trim_strings only to captured values with macro expansion, keeping static template intact', () => {
    const ctx = { userName: '旅人', charName: '林晚' };
    expect(applyTrimStrings('旅人说[杂音]你好', ['{{user}}说', '[杂音]'], ctx)).toBe('你好');
    // 静态模板里出现相同字样不会被 trim_strings 误删
    const out = expandReplaceRefs(
      '[杂音]正文:$1|保留$$',
      ['[杂音]内容', '[杂音]内容', 0, 'src'],
      ['[杂音]'],
      ctx,
    );
    expect(out).toBe('[杂音]正文:内容|保留$$');
  });
});
