import { describe, expect, it } from 'vitest';
import type { PromptInjectConfig } from '../api';
import {
  IMPORT_BUNDLE_KEY,
  detectInjectFileShape,
  mergeRegexEntries,
  parseImportBundle,
  regexDedupeKey,
} from './importBundle';

function injectCfg(mode: 'simple' | 'complex' = 'complex'): PromptInjectConfig {
  return {
    mode,
    simple: { banned_words_enabled: false } as PromptInjectConfig['simple'],
    floors: [
      { id: 'f0', name: '楼层0', content: '内容0', role: 'system', position: 'system', depth: 0, enabled: true, order: 0 },
    ],
  };
}

function bundleOf(sections: Record<string, unknown>): Record<string, unknown> {
  return {
    [IMPORT_BUNDLE_KEY]: 1,
    exported_at: '2026-10-09T00:00:00Z',
    generator: { app: 'kedai', version: '0.4.1' },
    app_mode: 'roleplay',
    sections,
  };
}

describe('酒馆配置包', () => {
  it('保留预设、角色提示词与正则，旧执行段只登记为跳过', () => {
    const full = bundleOf({
    preset_entries: { format: 'st_preset', text: JSON.stringify({ prompts: [{identifier: 'main', content: '原文'}] }) },
    flows: { flows: [{ steps: [] }] },
    prompts: { system: { roleplay: 'RP 词', task: '任务词' }, runtime: '运行时词' },
    skills: [{ name: '技能A', folder: '写作' }],
    regex_scripts: [{ script_name: '状态栏', find_regex: '/<P\\/>/g', replace_string: 'x', enabled: true }],
    plugins: [{ file: 'demo.json', folder: '工具', name: 'demo', description: 'd', script: 'return 1;' }],
  });
    const out = parseImportBundle(full);
    expect(out.sections.map((s) => s.key)).toEqual(['preset_entries', 'prompts', 'regex_scripts']);
    expect(out.sections[1].payload).toEqual({ system: 'RP 词' });
    expect(out.skipped.map((s) => s.key)).toEqual(['flows', 'skills', 'plugins']);
    expect(JSON.stringify(out.sections)).not.toMatch(/任务词|运行时词|return 1/);
  });

  it('新包使用单个提示词；只有任务或运行提示的旧包不得覆盖角色提示词', () => {
    const modern = parseImportBundle(bundleOf({ prompts: { system: '新词' } }));
    expect(modern.sections[0].payload).toEqual({ system: '新词' });
    const retired = parseImportBundle(bundleOf({
      prompts: { system: { task: '旧任务' }, runtime: '运行时', runtime_task: '旧任务' },
    }));
    expect(retired.sections).toEqual([]);
    expect(retired.skipped.map(s => s.key)).toEqual(['prompts']);
  });

  it('旧脚本、工具及运行提示文件不可作为配置单独导入', () => {
    for (const stale of [
      { name: 'legacy', script: 'return 1;' }, { skills: [{ name: 'legacy' }] },
      { flows: [{ steps: [] }] }, { steps: [] }, [{ name: 'legacy' }], '旧运行提示词', null,
    ]) {
      expect(() => parseImportBundle(stale)).toThrow(/无法识别/);
    }
  });
  it('版本 >1 拒绝(提示升级);缺 sections 拒绝', () => {
    expect(() => parseImportBundle({ [IMPORT_BUNDLE_KEY]: 2, sections: {} })).toThrow(/更新版本/);
    expect(() => parseImportBundle({ [IMPORT_BUNDLE_KEY]: 1 })).toThrow(/sections/);
  });

  it('未知段、空段和无效段不阻断有效内容', () => {
    const out = parseImportBundle(bundleOf({
      preset_entries: 'bad', prompts: { system: '词' }, regex_scripts: [], future_thing: { a: 1 },
    }));
    expect(out.sections.map(s => s.key)).toEqual(['prompts']);
    expect(out.skipped.map(s => s.key)).toEqual(['preset_entries', 'regex_scripts', 'future_thing']);
    expect(out.skipped[2].reason).toContain('未知段');
  });
});

describe('酒馆预设(顶层 prompts)', () => {
  const st = {
    name: '可待',
    prompts: [
      { identifier: 'a', name: 'A', content: 'x', role: 'system' },
      { identifier: 'b', name: 'B', content: 'y', role: 'user' },
    ],
    prompt_order: [],
    extensions: {
      regex_scripts: [
        { scriptName: '状态栏', findRegex: '/<P\\/>/g', replaceString: '<i>x</i>' },
        { scriptName: '去标记', findRegex: '<X/>', replaceString: '' },
      ],
    },
  };

  it('角色扮演:① 段(整文件交后端)+ 正则段(内嵌正则进全局库)同时产出', () => {
    const out = parseImportBundle(st, { fileName: 'preset.json' });
    expect(out.sections.map((s) => s.key)).toEqual(['preset_entries', 'regex_scripts']);
    const preset = out.sections[0];
    if (preset.key !== 'preset_entries' || preset.payload.format !== 'st_preset') throw new Error('段形状错误');
    expect(preset.payload.text).toContain('prompts');
    expect(preset.count).toBe(2);
    expect(out.sections[1].count).toBe(2);
  });

  it('无内嵌正则时不产出 正则段', () => {
    const noRegex = { ...st, extensions: {} };
    expect(parseImportBundle(noRegex).sections.map((s) => s.key)).toEqual(['preset_entries']);
  });

  it('detectInjectFileShape 与推导一致(prompts 数组 → st)', () => {
    expect(detectInjectFileShape(st)).toBe('st');
    expect(detectInjectFileShape(injectCfg())).toBe('kedai');
  });
});

describe('旧配置只识别内含的酒馆预设', () => {
  it.each(['simple', 'complex'] as const)('跳过 %s，不生成禁词提示或写入旧楼层', mode => {
    const cfg = { ...injectCfg(mode), simple: { banned_words: [{ word: '禁止' }] } };
    const before = JSON.stringify(cfg);
    for (const data of [cfg, bundleOf({ preset_entries: cfg })]) {
      const result = parseImportBundle(data);
      expect(result.sections).toEqual([]);
      expect(result.skipped.map(s => s.key)).toEqual(['preset_entries']);
      expect(result.skipped[0].reason).toContain('保留');
    }
    expect(JSON.stringify(cfg)).toBe(before);
  });

  it('提取备份内酒馆预设时保留原正文、角色顺序与专属扩展，不接入旧楼层', () => {
    const content = '  {{char}}\n  禁词，视角。\r\n';
    const config = { ...injectCfg(), mode: 'st_preset', st_preset: {
      name: '示例', prompts: [{ identifier: 'main', content, role: 'system', extra: { own: '值' } }],
      prompt_order: [{ identifier: 'main', enabled: false }], sampling: { temperature: 0.6 },
      raw_extra: { extensions: { own: { untouched: true } } },
    } };
    const before = JSON.stringify(config);
    for (const data of [config, bundleOf({ preset_entries: config })]) {
      const section = parseImportBundle(data).sections[0];
      if (section.key !== 'preset_entries') throw new Error('缺少原生预设');
      expect(section.payload.format).toBe('st_preset');
      expect(JSON.parse(section.payload.text)).toEqual({
        name: '示例', prompts: [{ identifier: 'main', content, role: 'system', own: '值' }],
        prompt_order: [{ character_id: 100001, order: config.st_preset.prompt_order }],
        temperature: 0.6, extensions: config.st_preset.raw_extra.extensions,
      });
    }
    expect(JSON.stringify(config)).toBe(before);
  });
});

describe('追加合并工具(纯函数)', () => {
  it('mergeRegexEntries:name+find_regex 两套键名去重;空键不去重直接追加', () => {
    const key = regexDedupeKey({ script_name: 'A', find_regex: 'x' });
    expect(key).toBe(regexDedupeKey({ scriptName: 'A', findRegex: 'x' }));
    const { merged, added } = mergeRegexEntries(
      [{ script_name: 'A', find_regex: 'x' }],
      [
        { scriptName: 'A', findRegex: 'x' }, // 同键 → 跳过
        { script_name: 'B', find_regex: 'y' },
        { replace_string: '只有替换体' }, // 空键 → 追加(后端再按宽进归一)
      ],
    );
    expect(added).toBe(2);
    expect(merged).toHaveLength(3);
  });
});
