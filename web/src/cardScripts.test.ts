// cardScripts 收集器测试(舰娘卡真实嵌套形态)
import { describe, expect, it } from 'vitest';
import {
  collectCardScripts,
  cardScriptCanonical,
  enabledCardScriptsOf,
  GLOBAL_TAVERN_SCRIPTS_KEY,
  globalScriptsOf,
  mergeEnabledCardScripts,
  presetScriptsOf,
  WORLDBOOK_BINDING_UID,
  worldbookBoundScriptsOf,
} from './cardScripts';

describe('collectCardScripts', () => {
  it('舰娘卡真实形态:嵌套对象 {"0":{"1":{"0":script,"1":script}}} 递归拉平', () => {
    const dataRaw = {
      extensions: {
        tavern_helper: {
          '0': {
            '1': {
              '0': { type: 'script', enabled: true, name: 'swipe 监听', id: 'a1', content: 'eventOn()' },
              '1': { type: 'script', enabled: true, name: 'MVU Zod 脚本', id: 'a2', content: 'zod()' },
              '2': { type: 'script', enabled: true, name: '變量腳本', id: 'a3', content: 'vars()' },
            },
          },
          '1': { variables: {} },
        },
      },
    };
    const scripts = collectCardScripts(dataRaw);
    expect(scripts.map((s) => s.name)).toEqual(['swipe 监听', 'MVU Zod 脚本', '變量腳本']);
    expect(scripts.every((s) => s.enabled)).toBe(true);
  });

  it('数组形态与 V3 data.extensions 布局兼容', () => {
    const v3 = {
      data: {
        extensions: {
          tavern_helper: [
            { type: 'script', name: 'a', content: 'x()', enabled: true },
            { type: 'script', name: 'b', content: 'y()', enabled: false },
          ],
        },
      },
    };
    const scripts = collectCardScripts(v3);
    expect(scripts).toHaveLength(2);
    expect(scripts[1].enabled).toBe(false);
  });

  it('disabled:true 与 enabled:false 都视为停用;非脚本节点与 variables 树不误判', () => {
    const dataRaw = {
      extensions: {
        tavern_helper: {
          scripts: [
            { type: 'script', name: 'on', content: 'a()', enabled: true },
            { name: 'weak', content: 'b()', id: 'w1' }, // 弱匹配:无 type 但有 id
            { name: 'not-script', content: 'not code' }, // 无特征键 → 跳过
          ],
          variables: { foo: { name: 'x', content: 'y' } }, // 变量树同名对 → 跳过
        },
      },
    };
    const scripts = collectCardScripts(dataRaw);
    expect(scripts.map((s) => s.name)).toEqual(['on', 'weak']);
  });

  it('空/缺失 tavern_helper 返回空数组', () => {
    expect(collectCardScripts(undefined)).toEqual([]);
    expect(collectCardScripts({})).toEqual([]);
    expect(collectCardScripts({ extensions: {} })).toEqual([]);
  });
});

describe('cardScriptCanonical / enabledCardScriptsOf', () => {
  it('canonical 带 kind 标记与 content(内容进哈希)', () => {
    const c = cardScriptCanonical([{ id: 'a', name: 'n', content: 'code', enabled: true }]);
    expect(c[0]).toEqual({ kind: 'th-script', id: 'a', name: 'n', content: 'code', enabled: true });
  });

  it('enabledCardScriptsOf 只留启用且非空的脚本', () => {
    const detail = {
      data_raw: {
        extensions: {
          tavern_helper: [
            { type: 'script', name: 'a', content: 'x()', enabled: true },
            { type: 'script', name: 'b', content: 'y()', enabled: false },
            { type: 'script', name: 'c', content: '   ', enabled: true },
          ],
        },
      },
    };
    expect(enabledCardScriptsOf(detail).map((s) => s.name)).toEqual(['a']);
  });
});

describe('Phase 5: worldbookBoundScriptsOf / presetScriptsOf / globalScriptsOf / mergeEnabledCardScripts', () => {
  it('解析 JSR v4.13.0 uid:1000001 世界书绑定脚本并拉平 folder/script 树（含停用文件夹继承与按钮保留）', () => {
    const entries = [
      { uid: 1, comment: '普通世界书', content: 'lore' },
      {
        uid: WORLDBOOK_BINDING_UID,
        comment: '[TavernHelper] Worldbook Scripts',
        content: 'binding placeholder',
        extra: {
          tavern_helper: {
            scripts: [
              {
                type: 'folder',
                id: 'f-on',
                name: '启用文件夹',
                enabled: true,
                scripts: [
                  {
                    type: 'script',
                    id: 'wb-1',
                    name: '世界书脚本1',
                    content: 'console.log(1)',
                    enabled: true,
                    info: '说明A',
                    button: { enabled: true, buttons: [{ name: '按钮1', visible: true }] },
                  },
                ],
              },
              {
                type: 'folder',
                id: 'f-off',
                name: '停用文件夹',
                enabled: false,
                scripts: [
                  { type: 'script', id: 'wb-2', name: '被文件夹停用', content: 'console.log(2)', enabled: true },
                ],
              },
              { type: 'script', id: 'wb-1', name: '重复ID', content: 'dup()', enabled: true },
            ],
          },
        },
      },
    ];
    const list = worldbookBoundScriptsOf(entries);
    expect(list.map((s) => ({ id: s.id, enabled: s.enabled, info: s.info }))).toEqual([
      { id: 'wb-1', enabled: true, info: '说明A' },
      { id: 'wb-2', enabled: false, info: undefined },
    ]);
    expect(list[0].buttons).toEqual([{ name: '按钮1', visible: true, scriptName: '世界书脚本1' }]);
  });

  it('兼容 comment 标记、旧版 tavern_helper_scripts 与 JSON content 绑定条目', () => {
    const legacy = worldbookBoundScriptsOf([
      {
        id: 99,
        comment: '[TavernHelper] Worldbook Scripts',
        tavern_helper_scripts: [{ type: 'script', id: 'leg-1', name: '旧版', content: 'legacy()', enabled: true }],
      },
      {
        id: 100,
        comment: '酒馆助手绑定数据（勿删）',
        content: JSON.stringify([{ type: 'script', id: 'json-1', name: 'JSON', content: 'j()', enabled: true }]),
      },
    ]);
    expect(legacy.map((s) => s.id)).toEqual(['leg-1', 'json-1']);
  });

  it('presetScriptsOf 解析预设 extensions.tavern_helper.scripts（含 raw_extra 包装）', () => {
    const presetA = {
      extensions: {
        tavern_helper: {
          scripts: [{ type: 'script', id: 'p-1', name: '预设脚本', content: 'presetRun()', enabled: true }],
        },
      },
    };
    const presetB = {
      raw_extra: {
        extensions: {
          tavern_helper: {
            scripts: [{ type: 'script', id: 'p-2', name: '预设脚本2', content: 'presetRun2()', enabled: true }],
          },
        },
      },
    };
    expect(presetScriptsOf(presetA).map((s) => s.id)).toEqual(['p-1']);
    expect(presetScriptsOf(presetB).map((s) => s.id)).toEqual(['p-2']);
  });

  it('globalScriptsOf 读取存储全局脚本，mergeEnabledCardScripts 按 global → preset → worldbook → character 合并去重', () => {
    const fakeStorage = {
      getItem: (k: string) =>
        k === GLOBAL_TAVERN_SCRIPTS_KEY
          ? JSON.stringify([
              { type: 'script', id: 'g-1', name: '全局', content: 'g()', enabled: true },
              { type: 'script', id: 'shared', name: '全局覆盖', content: 'sharedG()', enabled: true },
              { type: 'script', id: 'g-off', name: '停用', content: 'off()', enabled: false },
            ])
          : null,
    };
    const globals = globalScriptsOf(fakeStorage);
    expect(globals.map((s) => s.id)).toEqual(['g-1', 'shared', 'g-off']);

    const merged = mergeEnabledCardScripts(
      globals,
      [{ id: 'p-1', name: '预设', content: 'p()', enabled: true }],
      [{ id: 'wb-1', name: '世界书', content: 'w()', enabled: true }],
      [
        { id: 'shared', name: '角色同名', content: 'sharedC()', enabled: true },
        { id: 'c-1', name: '角色', content: 'c()', enabled: true },
      ],
    );
    expect(merged.map((s) => s.id)).toEqual(['g-1', 'shared', 'p-1', 'wb-1', 'c-1']);
    expect(merged.find((s) => s.id === 'shared')?.content).toBe('sharedG()');
  });
});
