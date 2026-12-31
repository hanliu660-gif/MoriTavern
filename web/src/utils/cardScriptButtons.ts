// cardScriptButtons.ts — TavernHelper 卡级脚本按钮注册表与事件派发（C9, L1）。
//
// 来源：
//   1. 角色卡 tavern_helper 静态声明的 `script.button.buttons`（随卡级沙箱启动载入）
//   2. 沙箱运行期调用 `appendInexistentScriptButtons` / `replaceScriptButtons` 动态登记
// 触发：点击按钮 → broadcastCardEvent(getScriptButtonEventName(name), { name })，
// 沙箱内通过 `eventOn(getButtonEvent(name), handler)` 接收。
import { computed, ref, type ComputedRef } from 'vue';
import { broadcastCardEvent } from './sandboxBroadcast';

export interface ScriptButtonEntry {
  name: string;
  visible: boolean;
  scriptName?: string;
  scriptId?: string;
}

const staticButtons = ref<ScriptButtonEntry[]>([]);
const dynamicButtons = ref<ScriptButtonEntry[]>([]);

/** 对齐 TavernHelper `getButtonEvent(name)` 的标准事件键（提供非默认 scriptId 时按脚本隔离） */
export function getScriptButtonEventName(buttonName: string, scriptId?: string): string {
  const sid = typeof scriptId === 'string' && scriptId.trim() && scriptId !== 'kedai-script'
    ? `${scriptId.trim()}_`
    : '';
  return `script_button_${sid}${String(buttonName ?? '')}`;
}

function buttonKey(button: ScriptButtonEntry): string {
  return JSON.stringify([button.scriptId ?? '', button.name]);
}

function normalizeButtons(raw: unknown): ScriptButtonEntry[] {
  if (!Array.isArray(raw)) return [];
  const out: ScriptButtonEntry[] = [];
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue;
    const o = item as { name?: unknown; visible?: unknown; scriptName?: unknown; scriptId?: unknown };
    const name = typeof o.name === 'string' ? o.name.trim() : '';
    if (!name) continue;
    out.push({
      name,
      visible: o.visible !== false,
      scriptName: typeof o.scriptName === 'string' ? o.scriptName : undefined,
      scriptId: typeof o.scriptId === 'string' && o.scriptId.trim() ? o.scriptId.trim() : undefined,
    });
  }
  return out;
}

/** 载入当前角色卡静态声明的脚本按钮（重建沙箱时重置动态按钮） */
export function setStaticCardScriptButtons(buttons: ScriptButtonEntry[]): void {
  staticButtons.value = normalizeButtons(buttons);
  dynamicButtons.value = [];
}

/** 响应沙箱 `appendInexistentScriptButtons`: 仅追加尚不存在的同名按钮 */
export function appendDynamicCardScriptButtons(raw: unknown): void {
  const incoming = normalizeButtons(raw);
  if (incoming.length === 0) return;
  const existing = new Set<string>([
    ...staticButtons.value.map(buttonKey),
    ...dynamicButtons.value.map(buttonKey),
  ]);
  const added: ScriptButtonEntry[] = [];
  for (const b of incoming) {
    if (existing.has(buttonKey(b))) continue;
    existing.add(buttonKey(b));
    added.push(b);
  }
  if (added.length > 0) {
    dynamicButtons.value = [...dynamicButtons.value, ...added];
  }
}

/** 响应沙箱 `replaceScriptButtons`: 整体替换动态按钮清单 */
export function replaceDynamicCardScriptButtons(raw: unknown): void {
  dynamicButtons.value = normalizeButtons(raw);
}

/** 切角/撤授权/销毁卡级沙箱时清空按钮条 */
export function clearCardScriptButtons(): void {
  staticButtons.value = [];
  dynamicButtons.value = [];
}

/** 合并并去重后的可见按钮列表（供聊天 UI 按钮栏订阅） */
export function useCardScriptButtons(): ComputedRef<ScriptButtonEntry[]> {
  return computed(() => {
    const merged = new Map<string, ScriptButtonEntry>();
    for (const b of staticButtons.value) merged.set(buttonKey(b), b);
    for (const b of dynamicButtons.value) merged.set(buttonKey(b), b);
    return Array.from(merged.values()).filter((b) => b.visible);
  });
}

/** 点击按钮: 向所有存活沙箱广播对应脚本按钮事件（含按脚本隔离的事件名与兼容旧全局事件名） */
export function triggerCardScriptButton(buttonName: string, scriptId?: string): void {
  const name = buttonName.trim();
  if (!name) return;
  const resolvedScriptId =
    scriptId ??
    dynamicButtons.value.find((b) => b.name === name)?.scriptId ??
    staticButtons.value.find((b) => b.name === name)?.scriptId;
  const payload = resolvedScriptId ? { name, scriptId: resolvedScriptId } : { name };
  broadcastCardEvent(getScriptButtonEventName(name), payload);
  if (resolvedScriptId && resolvedScriptId !== 'kedai-script') {
    broadcastCardEvent(getScriptButtonEventName(name, resolvedScriptId), payload);
  }
}
