import type * as api from '../api';
import type { useAppStore } from '../store';
import { extractRegexScriptsFromImport, parseScriptTreeImport, stripByExportWith } from '../scriptTreeIO';
import { analyzeTavernScriptCapabilities } from '../utils/tavernScriptDetect';
import { saveExportFile } from '../exportFile';
import { reportExportSuccess } from '../composables/useExportFeedback';

/** 强制所有脚本节点标记仅导出 data/button(全局勾选的导出语义) */
function forceExportWith(tree: api.ScriptTree): api.ScriptTree {
  const force = (n: api.ScriptTreeNode): api.ScriptTreeNode => {
    if (n.type === 'folder') return { ...n, scripts: n.scripts.map(force) };
    return { ...n, export_with: { data: true, button: true } };
  };
  return tree.map(force);
}

export async function exportScripts(tree: api.ScriptTree, scope: api.ScriptScope, onlyData: boolean) {
  const out = onlyData ? stripByExportWith(forceExportWith(tree)) : tree;
  const file = `脚本树-${scope}${onlyData ? '-仅data-button' : ''}.json`;
  const result = await saveExportFile(file, JSON.stringify(out, null, 2));
  if (!result.saved) return;
  return reportExportSuccess(result, `已导出 ${out.length} 个脚本节点${onlyData ? '（仅 data/button）' : ''}`);
}

export async function importScripts(
  parsed: unknown,
  fromOtherCharacter: boolean,
  store: Pick<ReturnType<typeof useAppStore>, 'regexScripts' | 'ensureRegexScriptsLoaded' | 'saveRegexScripts'>,
): Promise<{ kind: 'ok' | 'err'; text: string; nodes?: api.ScriptTree }> {
  const regexItems = extractRegexScriptsFromImport(parsed);
  if (regexItems && regexItems.length > 0) {
    if (fromOtherCharacter) {
      return { kind: 'err', text: '这是正则脚本。请从酒馆的正则页导入全局正则库。' };
    }
    await store.ensureRegexScriptsLoaded();
    const existing = store.regexScripts;
    const seen = new Set(
      existing.map(
        (r) => `${(r.script_name ?? '').trim().toLowerCase()}\u0001${r.find_regex ?? ''}`,
      ),
    );
    const added: unknown[] = [];
    for (const rawItem of regexItems) {
      const name = String(rawItem.script_name ?? rawItem.scriptName ?? '').trim().toLowerCase();
      const find = String(rawItem.find_regex ?? rawItem.findRegex ?? '');
      const key = `${name}\u0001${find}`;
      if (seen.has(key)) continue;
      seen.add(key);
      added.push(rawItem);
    }
    if (added.length === 0) {
      return {
        kind: 'ok',
        text: `识别为正则脚本（${regexItems.length} 条），均已存在于全局正则库中，无需重复导入。`,
      };
    } else {
      await store.saveRegexScripts([...existing, ...added]);
      return {
        kind: 'ok',
        text: `识别为正则脚本，已自动导入 ${added.length} 条到全局正则库并立即生效（可在上方「正则」页签查看与开关）。`,
      };
    }
  }
  const incoming = parseScriptTreeImport(parsed);
  const hasFetchHook = incoming.some((n) =>
    n.type === 'script'
      ? analyzeTavernScriptCapabilities(n.content, n.button?.buttons?.length ?? 0).hasFetchHook
      : n.scripts.some((s) => s.type === 'script' && analyzeTavernScriptCapabilities(s.content).hasFetchHook),
  );
  return {
    nodes: incoming,
    kind: 'ok',
    text: `已导入 ${incoming.length} 个脚本节点并重新分配编号。点击「保存导入的脚本」写入。${
      hasFetchHook ? '此脚本可以调整发给模型的消息，无法读取 API 密钥。' : ''
    }`,
  };
}
