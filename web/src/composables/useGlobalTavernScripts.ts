import { declaredScriptIcon, scriptPanelIcon } from '../utils/scriptPanelIcon';
// 全局酒馆助手脚本响应式数据源 + 独立控制面板弹窗开关（L2）。
// 根治此前 ScriptsModal 写入后端 SQLite (/api/scripts/tree?scope=global) 与 ChatWindow 读空 localStorage 的断链，
// 同时承载 Route B「独立隔离控制面板弹窗（ScriptPanelModal）」的跨组件打开状态（零首屏体积、零 store 环依赖）。
import { computed, ref } from 'vue';
import { getScriptTree, saveScriptTree } from '../api/scripts';
import type { ScriptNode, ScriptTree } from '../api/types';
import { globalScriptsOf, mergeEnabledCardScripts, type CardScript } from '../cardScripts';
import { parseScriptTreeImport } from '../scriptTreeIO';

export interface ScriptPanelTarget {
  id: string;
  name: string;
  content: string;
  info?: string;
  buttons?: Array<{ name: string; visible?: boolean }>;
  scope: 'global' | 'preset' | 'character';
  /** 可选：面板启动后自动触发的脚本按钮名（如从快捷栏点「⚙ 双马尾插件」直接展开设置面板） */
  initialButton?: string;
  /** 只有动作、没有可见控制台的角色脚本。收到回调结束通知后关闭临时帧。 */
  actionOnly?: boolean;
  fromShortcut?: boolean;
  icon?: string;
}

const globalScriptTree = ref<ScriptTree>([]);
const globalScriptsLoaded = ref(false);
const globalScriptsRev = ref(0);
export const activeScriptPanel = ref<ScriptPanelTarget | null>(null);

let inflightLoad: Promise<CardScript[]> | null = null;

function flattenEnabledTree(tree: ScriptTree): CardScript[] {
  const out: CardScript[] = [];
  const pushScript = (node: ScriptNode): void => {
    if (!node.enabled || !node.content.trim()) return;
    const rawBtns = node.button?.enabled === false ? [] : node.button?.buttons ?? [];
    out.push({
      id: node.id,
      name: node.name || '未命名脚本',
      enabled: true,
      content: node.content,
      info: node.info,
      icon: scriptPanelIcon(node, node.data) ?? declaredScriptIcon(node.content),
      buttons: rawBtns.map((b) => ({ name: b.name, visible: b.visible !== false })),
    });
  };
  for (const item of tree) {
    if (item.type === 'folder') {
      if (item.enabled === false) continue;
      for (const sub of item.scripts) {
        if (sub.type === 'script') pushScript(sub);
      }
    } else if (item.type === 'script') {
      pushScript(item);
    }
  }
  return out;
}

/** 当前全部已启用的全局酒馆脚本（后端 SQLite 优先，兼容合并旧 localStorage） */
export const enabledGlobalScripts = computed<CardScript[]>(() => {
  void globalScriptsRev.value;
  return mergeEnabledCardScripts(flattenEnabledTree(globalScriptTree.value), globalScriptsOf());
});

/** 全局脚本变更签名：供 ChatWindow watch 精准触发沙箱重载 */
export const globalScriptsSig = computed<string>(() =>
  enabledGlobalScripts.value.map((s) => `${s.id}:${s.content.length}`).join('|'),
);

/** 强制从后端重新拉取 scope=global 脚本树 */
export async function reloadGlobalScripts(): Promise<CardScript[]> {
  if (inflightLoad) return inflightLoad;
  inflightLoad = (async () => {
    try {
      const tree = await getScriptTree('global');
      globalScriptTree.value = Array.isArray(tree) ? tree : [];
      globalScriptsLoaded.value = true;
      globalScriptsRev.value += 1;
      return enabledGlobalScripts.value;
    } catch {
      globalScriptsLoaded.value = true;
      return enabledGlobalScripts.value;
    } finally {
      inflightLoad = null;
    }
  })();
  return inflightLoad;
}

/** 懒加载一次全局脚本（已有缓存时直接返回） */
export async function ensureGlobalScriptsLoaded(): Promise<CardScript[]> {
  if (globalScriptsLoaded.value) return enabledGlobalScripts.value;
  return reloadGlobalScripts();
}

/**
 * 将导入的独立酒馆助手脚本 JSON（如卢克之光 V11.1 `type: "script"`）写入后端全局脚本库并刷新响应式状态。
 * 按脚本名称去重覆盖同名顶层脚本，避免反复导入产生重复副本。
 */
export async function upsertGlobalScriptsFromImport(
  parsed: unknown,
): Promise<{ imported: ScriptNode[]; totalNodes: number }> {
  const incoming = parseScriptTreeImport(parsed);
  let existing: ScriptTree;
  try {
    const serverTree = await getScriptTree('global');
    existing = Array.isArray(serverTree) ? serverTree.slice() : [];
  } catch {
    existing = globalScriptTree.value.slice();
  }

  const incomingNames = new Set(
    incoming
      .filter((n): n is ScriptNode => n.type === 'script')
      .map((n) => n.name.trim().toLowerCase())
      .filter(Boolean),
  );
  const filtered = existing.filter((n) => {
    if (n.type !== 'script') return true;
    return !incomingNames.has(n.name.trim().toLowerCase());
  });
  const nextTree: ScriptTree = [...filtered, ...incoming];
  await saveScriptTree(nextTree, 'global');
  globalScriptTree.value = nextTree;
  globalScriptsLoaded.value = true;
  globalScriptsRev.value += 1;

  const imported: ScriptNode[] = [];
  for (const node of incoming) {
    if (node.type === 'script') imported.push(node);
    else if (node.type === 'folder') {
      for (const sub of node.scripts) {
        if (sub.type === 'script') imported.push(sub);
      }
    }
  }
  return { imported, totalNodes: nextTree.length };
}

export function openScriptPanel(target: ScriptPanelTarget): void {
  activeScriptPanel.value = target;
}

export function closeScriptPanel(): void {
  activeScriptPanel.value = null;
}

export function useGlobalTavernScripts() {
  return {
    globalScriptTree,
    globalScriptsLoaded,
    globalScriptsRev,
    enabledGlobalScripts,
    globalScriptsSig,
    activeScriptPanel,
    ensureGlobalScriptsLoaded,
    reloadGlobalScripts,
    upsertGlobalScriptsFromImport,
    openScriptPanel,
    closeScriptPanel,
  };
}

export function resetGlobalTavernScriptsForTest(): void {
  globalScriptTree.value = [];
  globalScriptsLoaded.value = false;
  globalScriptsRev.value = 0;
  activeScriptPanel.value = null;
  inflightLoad = null;
}
