import { describe, expect, it } from 'vitest';
import { availableShortcuts, declaresMvuActions, scriptShortcuts } from './scriptShortcuts';
import type { ScriptPanelTarget } from './useGlobalTavernScripts';

const source = 'https://testingcf.jsdelivr.net/gh/MagicalAstrogy/MagVarUpdate@beta/artifact/bundle.js';
const card: ScriptPanelTarget = {
  name: '变量', scope: 'character', id: 'vars', fromShortcut: true,
  content: `import '${source}';\n`,
  buttons: [{ name: '重新处理变量' }, { name: '重新读取初始变量' }, { name: '清除旧楼层变量' }, { name: '隐藏', visible: false }],
};
const registered = { name: '重新处理变量', visible: true, scriptId: 'vars' };

describe('脚本动作和面板分流', () => {
  it('只对已授权的原版变量模块提供声明的操作，不用重名去猜当前预设的功能', () => {
    const entries = availableShortcuts([card], [registered], true, false);
    expect(entries.map(x => x.label)).toEqual(['重新处理变量', '重新读取初始变量', '清除旧楼层变量']);
    expect(entries.map(x => x.mvu)).toEqual(['reprocess', 'read-init', 'compact']);
    expect(entries.every(x => !x.panel && !x.button)).toBe(true);
    expect(availableShortcuts([card], [registered], false, false)).toEqual([]);
    expect(availableShortcuts([card], [registered], true, true)).toEqual([]);
    for (const target of [
      { ...card, scope: 'preset' as const },
      { ...card, content: card.content.replace('testingcf.jsdelivr.net', 'other.invalid') },
      { ...card, content: card.content + 'runCustomCode()' },
    ]) expect(scriptShortcuts([target], [registered]).some(x => x.mvu)).toBe(false);
  });

  it('纯文本卡只有启用可识别变量操作时才需要提示授权', () => {
    expect(declaresMvuActions(card)).toBe(true);
    expect(declaresMvuActions({ ...card, buttons: [{ name: '快照楼层', visible: false }] })).toBe(false);
    expect(declaresMvuActions({ ...card, buttons: [{ name: '未知' }] })).toBe(false);
    expect(declaresMvuActions({ ...card, content: card.content + 'work()' })).toBe(false);
  });

  it('已显示的旧卡操作接原生变量功能，未知扩展不冒充重试', () => {
    const buttons = ['快照楼层', '重演楼层', '重试额外模型解析', '增量校正额外模型解析'].map(name => ({ name }));
    const entries = scriptShortcuts([{ ...card, buttons }], []);
    expect(entries.map(x => x.mvu)).toEqual(['pin', 'replay', 'retry', 'unavailable']);
    expect(entries.every(x => !x.panel && !x.button)).toBe(true);
  });

  it('注册过的纯动作直接转交后台，创建界面的按钮仍只启动绑定的面板', () => {
    const action = { ...card, content: "eventOn(getButtonEvent('重新处理变量'), () => run())" };
    const [entry] = scriptShortcuts([action], [registered]);
    expect(entry.button).toEqual(registered);
    expect(entry.panel).toBeUndefined();
    const ready = { ...action, content: `$(async () => { ${action.content} })` };
    expect(scriptShortcuts([ready], [registered])[0].button).toEqual(registered);
    // 无常驻沙箱登记时，不向空总线发送。让临时帧在动作完成后自行退出。
    expect(scriptShortcuts([ready], [])[0].panel).toMatchObject({ initialButton: registered.name, actionOnly: true });
    expect(scriptShortcuts([{ ...ready, content: "import 'dependency';" + ready.content }], [])[0].button).toBeUndefined();
    const popup = { ...action, content: action.content + "; $('<div>').appendTo('body')" };
    expect(scriptShortcuts([popup], [registered])[0].panel).toBeDefined();
    const ui = { ...action, content: action.content + "; document.body.appendChild(document.createElement('div'))" };
    expect(scriptShortcuts([ui], [registered])[0].panel?.initialButton).toBe(registered.name);
  });

  it('无登记的角色卡按钮按可见声明列出，点选后才传具体动作', () => {
    const all = scriptShortcuts([{ ...card, content: 'document.body.appendChild(node)' }], []);
    expect(all.map(x => x.panel?.initialButton)).toEqual(card.buttons!.slice(0, 3).map(b => b.name));
    expect(new Set(all.map(x => x.key)).size).toBe(3);
  });
});
