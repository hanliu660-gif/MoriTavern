import * as api from '../api';
import { showToast } from '../composables/useFeedback';
import type { MvuDialogAction } from '../composables/useMvuDialog';
import { runMvuHistory } from './mvuHistory';
import { safeModeActive } from '../composables/useSafeMode';
import { emitMvuEvent, MVU_EVENTS } from '../mvu/host';
import { conflict, mergeChanges } from '../mvu/mergeChanges';
import { applyInitVarContent } from '../mvu/initvar';
import { applyMvuCommands, replayMvuVariables, withInitVarSeed, type MvuVars } from '../mvu/mvuStore';
import { parseUpdateVariable } from '../mvu/parser';
import { computeDeltaData, emptyVariables, jsonEqual } from '../mvu/variables';
import { broadcastMvuUpdate } from '../utils/sandboxBroadcast';
import { useCharacterStore } from './character';
import { useChatStore } from './chat';

type Chat = ReturnType<typeof useChatStore>;
const busy = new WeakSet<Chat>();

function reprocess(chat: Chat, index: number, before: MvuVars): MvuVars | null {
  const parsed = parseUpdateVariable(chat.messages[index].content);
  if (!parsed.commands.length) return null;
  // 与编辑后重算相同。回放时隔离旧快照，避免深合并改动之前的消息。
  const earlier = chat.messages.slice(0, index).filter(m => m.role === 'assistant')
    .map(({ role, content, extra }) => ({ role, content, extra: { mvu: extra.mvu } }));
  const base = replayMvuVariables(JSON.parse(JSON.stringify(earlier)));
  if (index === 0 && parsed.initvar) applyInitVarContent(base, parsed.initvar);
  const seeded = withInitVarSeed(base, chat.initVarEntries);
  const result = applyMvuCommands(seeded, parsed.commands, index === 0 ? undefined : parsed.initvar);
  if (index === 0 && !Object.keys(before.stat_data).length) return result;
  const stat = mergeChanges(seeded.stat_data, result.stat_data, before.stat_data, true);
  const display = mergeChanges(seeded.display_data, result.display_data, before.display_data, false);
  return { ...before, stat_data: stat, display_data: display, delta_data: computeDeltaData(before.stat_data, stat, display) };
}

/** 仅供用户点选已授权角色的 MVU 操作。不会运行外部脚本或改写消息正文。 */
export async function runManualMvu(action: 'reprocess' | 'read-init' | MvuDialogAction): Promise<void> {
  const chat = useChatStore();
  const character = useCharacterStore();
  const { currentCharacterId: cid, currentScriptHash: hash } = character;
  const { currentSessionId: sid, chatRevision: revision, messages, mvuVariables: before } = chat;
  const authorized = () => !safeModeActive.value && character.currentScriptAuthorized;
  const idle = () => !chat.chatUnavailable && !chat.generating && !chat.stopping;
  if (!authorized()) { showToast('请先确认当前角色的脚本授权。', 'info'); return; }
  if (!idle() || busy.has(chat)) { showToast('请等当前操作完成后再试。', 'info'); return; }
  const index = messages.map(m => m.role).lastIndexOf('assistant');
  const target = messages[index];
  if (!cid || !sid || !target || target.id <= 0 || target.streaming ||
      chat.sessions.some(s => s.id === sid && s.character_id !== cid)) {
    showToast('请先打开一段已有角色回复的对话。', 'info');
    return;
  }
  const { id, content, extra } = target;
  const swipe = extra.swipe_id;
  const count = messages.length;
  const current = () => authorized() && idle() && cid === character.currentCharacterId &&
    hash === character.currentScriptHash && sid === chat.currentSessionId && revision === chat.chatRevision &&
    chat.messages === messages && count === messages.length && target === messages[index] &&
    target.id === id && target.content === content && target.extra === extra && extra.swipe_id === swipe &&
    chat.mvuVariables === before;

  busy.add(chat);
  let snapshotWritten = false;
  try {
    if (action !== 'read-init' && action !== 'reprocess') {
      await runMvuHistory(action, chat, cid, sid, index, current);
      return;
    }
    let entries: Record<string, string> | undefined;
    let next: MvuVars | null;
    if (action === 'read-init') {
      entries = await api.fetchInitVars(cid);
      if (!current()) return;
      if (!Object.keys(withInitVarSeed(emptyVariables(), entries).stat_data).length) {
        if (!Object.keys(entries).length) chat.initVarEntries = entries;
        showToast('当前角色没有可读取的初始变量。', 'info');
        return;
      }
      next = withInitVarSeed(before, entries);
    } else {
      next = reprocess(chat, index, before);
      if (!next) { showToast('最后一条角色回复没有可重算的更新指令。', 'info'); return; }
    }
    if (jsonEqual(next.stat_data, before.stat_data)) {
      if (entries) chat.initVarEntries = entries;
      showToast(entries ? '已重读初始变量，没有缺项。' : '已核对更新指令，当前变量没有变化。', 'info');
      return;
    }

    const snap: api.MvuSnapshot = { ...next, schema: { ...next.schema } };
    const receipt = await api.saveMessageVariables(sid, id, snap);
    if (!current()) return;
    const saved = receipt?.extra?.mvu as api.MvuSnapshot | undefined;
    if (receipt.id !== id || receipt.session_id !== sid || receipt.role !== 'assistant' || receipt.content !== content ||
        !jsonEqual(saved?.stat_data, snap.stat_data) || !jsonEqual(saved?.display_data, snap.display_data)) {
      throw new Error('未能确认消息变量快照');
    }
    snapshotWritten = true;
    const result = await api.saveAssistantVars(sid, next.stat_data);
    if (!current()) return;
    if (result?.ok !== true) throw new Error('会话变量保存失败');
    if (entries) chat.initVarEntries = entries;
    target.extra = { ...extra, mvu: snap };
    chat.mvuVariables = next;
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
    broadcastMvuUpdate(next, before);
    showToast(entries ? '已补齐缺少的初始变量。' : '已重新处理最后一条角色回复的变量。', 'success');
  } catch (error) {
    if (!current()) return;
    if (error === conflict) showToast(conflict.message, 'info');
    else showToast(snapshotWritten ? '消息快照已保存，会话变量未能同步，请重新打开对话核对。' : '未能完成变量操作，请稍后再试。', 'error');
  } finally {
    busy.delete(chat);
  }
}
