// 显示层正则合并口径回归(IMPHUB ⑥):全局在前、卡级在后;空全局不引入抖动。
import { describe, expect, it } from 'vitest';
import type { RegexScript } from '../api';
import { mergedRegexScripts } from './regexMerge';

function script(id: string, name: string): RegexScript {
  return {
    id,
    script_name: name,
    find_regex: id,
    replace_string: '',
    markdown_only: false,
    enabled: true,
  };
}

describe('mergedRegexScripts(全局 + 卡级)', () => {
  it('顺序:全局在前、卡级在后(卡级更具体,后应用覆盖)', () => {
    const out = mergedRegexScripts([script('g', '全局')], [script('c', '卡级')]);
    expect(out.map((s) => s.id)).toEqual(['g', 'c']);
  });

  it('无全局库:返回卡级数组原引用(与历史行为逐字节一致,不引入缓存键抖动)', () => {
    const card = [script('c', '卡级')];
    expect(mergedRegexScripts([], card)).toBe(card);
    expect(mergedRegexScripts(null, card)).toBe(card);
    expect(mergedRegexScripts(undefined, card)).toBe(card);
  });

  it('无卡级库:返回全局新数组;两处皆空:空数组', () => {
    const g = [script('g', '全局')];
    expect(mergedRegexScripts(g, [])).toEqual(g);
    expect(mergedRegexScripts(g, [])).not.toBe(g); // 拷贝:调用方改写不污染 store
    expect(mergedRegexScripts([], [])).toEqual([]);
    expect(mergedRegexScripts(null, null)).toEqual([]);
  });

  it('三层合并:全局 → 预设专属 → 卡级，且按 (script_name, find_regex) 去重避免重复生效', () => {
    const g = [script('re-1', '思维链折叠'), script('re-g', '全局独有')];
    const p = [script('re-1', '思维链折叠'), script('re-p', '小猫面板')];
    const c = [script('re-c', '角色卡界面')];
    const out = mergedRegexScripts(g, c, p);
    expect(out.map((s) => s.script_name)).toEqual(['思维链折叠', '全局独有', '小猫面板', '角色卡界面']);
  });

  it('禁用的全局同名正则不遮蔽已启用的预设/卡级正则，已启用规则亦不被禁用副本降级', () => {
    const disabledGlobal: RegexScript = { ...script('re-fold', '思维链折叠'), enabled: false, replace_string: 'old' };
    const enabledPreset: RegexScript = { ...script('re-fold', '思维链折叠'), enabled: true, replace_string: 'preset-html' };
    const out = mergedRegexScripts([disabledGlobal], [], [enabledPreset]);
    expect(out).toHaveLength(1);
    expect(out[0].enabled).toBe(true);
    expect(out[0].replace_string).toBe('preset-html');

    const disabledCard: RegexScript = { ...script('re-fold', '思维链折叠'), enabled: false, replace_string: 'card-off' };
    const out2 = mergedRegexScripts([enabledPreset], [disabledCard], []);
    expect(out2).toHaveLength(1);
    expect(out2[0].enabled).toBe(true);
    expect(out2[0].replace_string).toBe('preset-html');
  });
});
