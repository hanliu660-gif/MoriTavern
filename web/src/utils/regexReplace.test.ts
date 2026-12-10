import { describe, it, expect } from 'vitest';
import {
  splitJsRegex,
  compileRegexScript,
  substituteFindMacros,
  substituteReplaceMacros,
  applyTrimStrings,
  expandReplaceRefs,
} from './regexReplace';
import { stripHiddenPlaceholders } from '../render';

describe('utils/regexReplace (ST regex 5-gate helpers)', () => {
  it('defaults slashless ST regexes to global g while preserving explicit /.../flags', () => {
    expect(splitJsRegex('<fox_tip>[\\s\\S]*?<\\/fox_tip>')).toEqual({
      pattern: '<fox_tip>[\\s\\S]*?<\\/fox_tip>',
      flags: 'g',
    });
    expect(splitJsRegex('/foo/')).toEqual({ pattern: 'foo', flags: '' });
    expect(splitJsRegex('/foo/gi')).toEqual({ pattern: 'foo', flags: 'gi' });

    const slashless = compileRegexScript('<fox_tip>[\\s\\S]*?<\\/fox_tip>');
    expect(slashless?.global).toBe(true);
    expect('a<fox_tip>1</fox_tip>b<fox_tip>2</fox_tip>c'.replace(slashless!, '')).toBe('abc');

    const explicitNoG = compileRegexScript('/<fox_tip>[\\s\\S]*?<\\/fox_tip>/');
    expect(explicitNoG?.global).toBe(false);
    expect('a<fox_tip>1</fox_tip>b<fox_tip>2</fox_tip>c'.replace(explicitNoG!, '')).toBe('ab<fox_tip>2</fox_tip>c');
  });

  it('handles substitute_regex modes 0 (NONE), 1 (RAW), and 2 (ESCAPED)', () => {
    const ctx = { userName: 'A.B(1)', charName: '林*晚' };
    expect(substituteFindMacros('{{user}}|{{char}}', 0, ctx)).toBe('{{user}}|{{char}}');
    expect(substituteFindMacros('{{user}}|{{char}}', 1, ctx)).toBe('A.B(1)|林*晚');
    expect(substituteFindMacros('{{user}}|{{char}}', 2, ctx)).toBe('A\\.B\\(1\\)|林\\*晚');
  });

  it('expands {{getvar::path}} and {{getglobalvar::path}} case-insensitively in find & replace macros', () => {
    const ctx = {
      userName: '旅人',
      charName: '林晚',
      vars: { hp: '100+5', player: { title: '[勇者]' } },
      globalVars: { world: { tag: 'v2.0*' } },
    };
    expect(substituteFindMacros('{{GETVAR::hp}}|{{GetGlobalVar::world.tag}}', 1, ctx)).toBe('100+5|v2.0*');
    expect(substituteFindMacros('{{getvar::player.title}}|{{getglobalvar::world.tag}}', 2, ctx)).toBe(
      '\\[勇者\\]|v2\\.0\\*',
    );
    expect(
      substituteReplaceMacros('{{USER}}={{getvar::player.title}} ({{getglobalvar::world.tag}}) {{getvar::missing}}', ctx),
    ).toBe('旅人=[勇者] (v2.0*) ');
    // 原型链污染键安全拒绝
    expect(substituteReplaceMacros('{{getvar::__proto__.polluted}}', ctx)).toBe('');
  });

  it('stripHiddenPlaceholders calls substituteFindMacros and respects original regex flags', () => {
    const scripts = [
      {
        id: 'h1',
        script_name: '按变量隐藏',
        find_regex: '/\\[{{getvar::secret}}\\]/',
        replace_string: '',
        markdown_only: true,
        enabled: true,
        substitute_regex: 2,
      },
    ];
    const out = stripHiddenPlaceholders('[a+b] keep [a+b]', scripts, 0, 2, { vars: { secret: 'a+b' } });
    // 无 g flag：仅隐藏首个匹配，且 + 被 mode=2 正确转义
    expect(out).toBe(' keep [a+b]');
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
