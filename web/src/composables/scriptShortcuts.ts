import { openScriptPanel, type ScriptPanelTarget } from './useGlobalTavernScripts';
import { triggerCardScriptButton, type ScriptButtonEntry } from '../utils/cardScriptButtons';
import { showToast } from './useFeedback';
import type { MvuDialogAction } from './useMvuDialog';

export interface ScriptShortcut {
  key: string;
  label: string;
  title: string;
  panel?: ScriptPanelTarget;
  button?: ScriptButtonEntry;
  mvu?: 'reprocess' | 'read-init' | MvuDialogAction | 'unavailable';
}

// 只匹配已知的整段入口。包含其他业务逻辑的脚本仍使用自己的事件处理器。
const mvuEntry = /^\s*import\s*(['"])https:\/\/(?:cdn|testingcf|fastly|gcore)\.jsdelivr\.net\/gh\/MagicalAstrogy\/MagVarUpdate(?:@[\w.-]+)?\/artifact\/bundle\.js\1\s*;?\s*$/i;

function mvuAction(label: string): ScriptShortcut['mvu'] {
  if (label === '重新处理变量') return 'reprocess';
  if (label === '重新读取初始变量') return 'read-init';
  if (label === '快照楼层') return 'pin';
  if (label === '重演楼层') return 'replay';
  if (label === '重试额外模型解析') return 'retry';
  if (label === '清除旧楼层变量') return 'compact';
  return 'unavailable';
}

/** 纯文本卡没有 HTML 引导。仅检查静态声明，不在授权前安装脚本。 */
export function declaresMvuActions(script: { content: string; buttons?: Array<{ name: string; visible?: boolean }> }): boolean {
  return mvuEntry.test(script.content) && !!script.buttons?.some(b =>
    b.visible !== false && mvuAction(b.name.trim()) !== 'unavailable');
}

function isBackgroundAction(content: string): boolean {
  // $(fn) 仅等待就绪。选择节点、构建控件的 jQuery 调用仍留给可见面板。
  return /\b(?:eventOnButton|getButtonEvent)\s*\(/.test(content) &&
    !/\b(?:document|attachShadow|createElement|appendChild|insertAdjacentHTML|showModal|popup|Popup|showPopup|render|createApp)\b|<\s*(?:div|dialog|button)\b/.test(content) &&
    !/\$\s*\((?!\s*(?:async\s*)?(?:function\b|\(\s*\)\s*=>))/.test(content);
}

// 动态导入期间可能切换角色、撤回授权或进入安全模式，执行前再次核对入口。
export async function activateScriptShortcut(entry: ScriptShortcut, isCurrent: () => boolean): Promise<void> {
  if (!isCurrent()) return;
  if (entry.mvu === 'unavailable') {
    showToast('此操作需要角色卡的外部变量插件，森屿暂不支持。');
  } else if (entry.mvu) {
    try {
      const { runManualMvu } = await import('../stores/manualMvu');
      if (isCurrent()) await runManualMvu(entry.mvu);
    } catch {
      showToast('未能完成变量操作，请检查当前会话。', 'error');
    }
  } else if (entry.panel) {
    openScriptPanel({ ...entry.panel, fromShortcut: true });
  } else if (entry.button) {
    triggerCardScriptButton(entry.label, entry.button.scriptId);
  }
}

// 旧按钮可能不带编号。只在声明唯一且脚本名也相符时按名称关联。
export function scriptShortcuts(panels: ScriptPanelTarget[], buttons: ScriptButtonEntry[]): ScriptShortcut[] {
  const entries: ScriptShortcut[] = [];
  const used = new Set<ScriptButtonEntry>();
  const unique = new Map(panels.map(p => [JSON.stringify([p.scope, p.id]), p]));
  const visible = [...new Map(buttons.filter(b => b.visible).map(b =>
    [JSON.stringify([b.scriptId, b.scriptName, b.name]), b])).values()];
  const owners = new Map<ScriptButtonEntry, ScriptPanelTarget>();
  for (const button of visible) {
    const matches = [...unique.values()].filter(p =>
      (button.scriptId ? button.scriptId === p.id : Boolean(button.scriptName && button.scriptName === p.name)) &&
      p.buttons?.some(b => b.visible !== false && b.name.trim() === button.name.trim()));
    const named = matches.length > 1 ? matches.filter(p => p.name === button.scriptName) : matches;
    if (named.length === 1) owners.set(button, named[0]);
  }
  for (const [key, panel] of unique) {
    const associated = visible.filter(b => owners.get(b) === panel);
    const card = panel.scope === 'character';
    const native = card && mvuEntry.test(panel.content);
    const labels = new Set(panel.buttons?.filter(b => b.visible !== false).map(b => b.name.trim()).filter(Boolean));
    const ambiguous = visible.some(b => !owners.has(b) && labels.has(b.name) &&
      (b.scriptId ? b.scriptId === panel.id : b.scriptName === panel.name));
    const direct = card && !native && isBackgroundAction(panel.content);
    if (!ambiguous && labels.size && (native || (card && panel.fromShortcut && !associated.length))) {
      for (const button of associated) used.add(button);
      for (const label of labels) {
        const entry = { key: key + ':' + label, label, title: panel.name + ' · ' + label };
        if (native) entries.push({ ...entry, mvu: mvuAction(label) });
        else entries.push({ ...entry, panel: { ...panel, initialButton: label, actionOnly: direct } });
      }
    } else if (associated.length) {
      for (const button of associated) {
        used.add(button);
        entries.push({
          key: `${key}:${button.name}`, label: button.name, title: `${panel.name} · ${button.name}`,
          ...(direct ? { button } : { panel: { ...panel, initialButton: button.name } }),
        });
      }
    } else {
      entries.push({ key, label: panel.name, title: `打开「${panel.name}」控制面板`, panel });
    }
  }
  for (const button of visible) {
    if (used.has(button)) continue;
    entries.push({
      key: `card:${button.scriptId ?? button.scriptName ?? ''}:${button.name}`,
      label: button.name, title: button.scriptName ? `${button.scriptName} · ${button.name}` : button.name,
      button,
    });
  }
  return entries;
}

// 两种布局和折叠数字共用这份筛选。授权前只显示全局和有效预设的入口。
export function availableShortcuts(
  panels: ScriptPanelTarget[], buttons: ScriptButtonEntry[], authorized: boolean, safe: boolean,
): ScriptShortcut[] {
  if (safe) return [];
  return scriptShortcuts(authorized ? panels : panels.filter(p => p.scope !== 'character'), authorized ? buttons : []);
}
