// 数据管理:聊天导入/导出/清空 + 界面项(Agent 面板开关、安全 HTML 渲染、脚本授权)。
import { computed, ref, toRef } from 'vue';
import { useAppStore } from '../store';
import { storeToRefs } from 'pinia';
import * as api from '../api';
import { useSettingsDraft } from './useSettingsDraft';
import { askConfirm } from './useFeedback';
import { reportExportSuccess } from './useExportFeedback';

export function useDataManager() {
  const store = useAppStore();
  const { currentSessionId } = storeToRefs(store);
  const undo = useSettingsDraft(() => ({ undoEnabled: store.undoEnabled }));
  const undoEnabled = toRef(undo.draft, 'undoEnabled');
  const undoSaving = ref(false);
  let undoRevision = 0;

  const importError = ref('');
  /** 导出成功提示(成功 3 秒后自动清除) */
  const exportMsg = ref('');
  /** 回退快照(undo)开关保存反馈(成功/失败,3 秒后自动清除) */
  const undoMsg = ref('');

  /** 切换回退快照(undo)开关:立即保存到服务端设置(批次 6.1b) */
  async function saveUndoEnabled(): Promise<void> {
    if (undoSaving.value) return;
    undoSaving.value = true;
    const revision = ++undoRevision;
    const sent = { ...undo.draft };
    undoMsg.value = '';
    try {
      await store.saveSettings({ undo_enabled: sent.undoEnabled });
      undo.markSaved(sent);
      undoMsg.value = store.undoEnabled ? '已开启回退快照' : '已关闭回退快照';
    } catch (e) {
      undoEnabled.value = store.undoEnabled;
      undoMsg.value = `保存失败:${(e as Error).message}`;
    } finally {
      undoSaving.value = false;
      setTimeout(() => { if (undoRevision === revision) undoMsg.value = ''; }, 3000);
    }
  }

  function characterLabel(id: string): string {
    const character = store.characters.find((item) => item.id === id);
    return character?.chara_name ?? character?.name ?? `角色 ${id.slice(0, 8)}`;
  }

  async function confirmRevokeScriptAuthorization(characterId: string): Promise<void> {
    const ok = await askConfirm({
      title: '撤销脚本授权',
      message: `撤销“${characterLabel(characterId)}”的角色卡 JavaScript 授权？\n\n安全 HTML 渲染不受影响。`,
      confirmText: '撤销授权',
      danger: true,
    });
    if (ok) {
      store.revokeCharacterScripts(characterId);
    }
  }

  async function exportChat(): Promise<void> {
    if (!currentSessionId.value) {
      importError.value = '请先选择一个角色会话再导出';
      return;
    }
    importError.value = '';
    try {
      const res = await store.exportCurrentChat();
      if (!res.saved) return; // 用户在保存对话框中取消
      exportMsg.value = reportExportSuccess(res, '已导出当前会话 JSON');
      setTimeout(() => (exportMsg.value = ''), 6000);
    } catch (e) {
      importError.value = `导出失败:${(e as Error).message}`;
    }
  }

  async function exportChatJsonl(): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid) {
      importError.value = '请先选择一个角色会话再导出';
      return;
    }
    importError.value = '';
    try {
      const text = await api.exportChatJsonl(sid);
      const { saveJsonlFile } = await import('../exportFile');
      const fileName = `kedai-chat-${new Date().toISOString().replace(/[:.]/g, '-')}.jsonl`;
      const res = await saveJsonlFile(fileName, text);
      if (!res.saved) return;
      exportMsg.value = reportExportSuccess(res, '已导出酒馆 .jsonl');
      setTimeout(() => (exportMsg.value = ''), 6000);
    } catch (e) {
      importError.value = `导出失败:${(e as Error).message}`;
    }
  }

  return {
    importError, exportMsg, characterLabel, confirmRevokeScriptAuthorization,
    exportChat, exportChatJsonl,
    undoEnabled, undoSaving, undoMsg, saveUndoEnabled,
  };
}

export function useGenerationParams({ onlyChanged = false } = {}) {
  const store = useAppStore();
  const read = () => ({
    temperature: store.temperature,
    topP: store.topP,
    maxTokens: store.maxTokens,
    maxContextTokens: store.maxContextTokens,
    mvuVarsPosition: store.mvuVarsPosition,
    mvuModel: store.mvuModel,
    mvuTemperatureInput: store.mvuTemperatureInput,
    maxToolRounds: store.maxToolRounds,
    toolHistoryKeepRounds: store.toolHistoryKeepRounds,
    toolHistoryBudgetTokens: store.toolHistoryBudgetTokens,
    sessionTokenBudget: store.sessionTokenBudget,
    sessionBudgetAction: store.sessionBudgetAction,
    loopGuardSemanticWindow: store.loopGuardSemanticWindow,
    loopGuardSemanticMinCalls: store.loopGuardSemanticMinCalls,
    loopGuardSemanticMaxDistinct: store.loopGuardSemanticMaxDistinct,
    compactionMode: store.compactionMode,
    compactionThreshold: store.compactionThreshold,
    compactionKeepRecent: store.compactionKeepRecent,
    compactionSnipBytes: store.compactionSnipBytes,
    memoryDistillEnabled: store.memoryDistillEnabled,
    memoryInjectLimit: store.memoryInjectLimit,
    memoryInjectCharBudget: store.memoryInjectCharBudget,
    memoryMaxEntries: store.memoryMaxEntries,
    worldbookSyncCharacterEnabled: store.worldbookSyncCharacterEnabled,
    worldbookSyncGlobalEnabled: store.worldbookSyncGlobalEnabled,
  });
  const { draft, markSaved } = useSettingsDraft(read);
  const dirty = computed(() => {
    const current = read();
    return (Object.keys(current) as (keyof typeof draft)[]).some(key => !Object.is(draft[key], current[key]));
  });
  let revision = 0;

  const tempLabel = computed(() => `${Math.round(draft.temperature * 100)}%`);
  const topPLabel = computed(() => `${Math.round(draft.topP * 100)}%`);
  const ctxLabel = computed(() =>
    draft.maxContextTokens >= 1000 ? `${(draft.maxContextTokens / 1000).toFixed(1)}k` : String(draft.maxContextTokens),
  );

  const fields = (value: typeof draft) => ({
    default_temperature: value.temperature,
    default_top_p: value.topP,
    default_max_tokens: value.maxTokens,
    tool_history_budget_tokens: value.toolHistoryBudgetTokens,
    session_token_budget: value.sessionTokenBudget,
    session_budget_action: value.sessionBudgetAction,
    loop_guard_semantic_window: value.loopGuardSemanticWindow,
    loop_guard_semantic_min_calls: value.loopGuardSemanticMinCalls,
    loop_guard_semantic_max_distinct: value.loopGuardSemanticMaxDistinct,
    max_tool_rounds: value.maxToolRounds,
    tool_history_keep_rounds: value.toolHistoryKeepRounds,
    max_context_tokens: value.maxContextTokens,
    compaction_mode: value.compactionMode,
    compaction_threshold: value.compactionThreshold,
    compaction_keep_recent: value.compactionKeepRecent,
    compaction_snip_bytes: value.compactionSnipBytes,
    memory_distill_enabled: value.memoryDistillEnabled,
    memory_inject_limit: value.memoryInjectLimit,
    memory_inject_char_budget: value.memoryInjectCharBudget,
    memory_max_entries: value.memoryMaxEntries,
    worldbook_sync_character_enabled: value.worldbookSyncCharacterEnabled,
    worldbook_sync_global_enabled: value.worldbookSyncGlobalEnabled,
  });

  const saveParams = ref(false);
  const paramsMsg = ref('');

  async function saveParamsNow(): Promise<void> {
    if (saveParams.value) return;
    const current = ++revision;
    const sent = { ...draft };
    saveParams.value = true;
    paramsMsg.value = '';
    try {
      const { mvuTemperatureInput, mvuModel, ...numbers } = sent;
      const temp = String(mvuTemperatureInput).trim();
      const mvuTemperature = temp ? Number(temp) : -1;
      if (temp && (!Number.isFinite(mvuTemperature) || mvuTemperature < 0 || mvuTemperature > 2)) {
        throw new Error('变量生成温度须为 0 到 2 的数值，留空可恢复默认。');
      }
      if (Object.values(numbers).some((value: unknown) => value === '' || (typeof value === 'number' && !Number.isFinite(value)))) {
        throw new Error('请完整填写生成参数中的数值。');
      }
      // 回复页与快捷入口共用一份草稿。只调整回复长度时，不回写其他分区的设置。
      const patch: Partial<ReturnType<typeof fields>> = fields(sent);
      if (onlyChanged) {
        const current = fields(read());
        for (const key of Object.keys(current) as (keyof typeof current)[]) {
          if (Object.is(current[key], patch[key])) delete patch[key];
        }
      }
      const payload = {
        ...patch,
        ...(sent.mvuVarsPosition !== store.mvuVarsPosition && { mvu_vars_position: sent.mvuVarsPosition }),
        ...(mvuModel.trim() !== store.mvuModel && { mvu_model: mvuModel.trim() }),
        ...(temp !== store.mvuTemperatureInput && { mvu_temperature: mvuTemperature }),
      };
      // 全量保存等到队列实际发送时才读独立开关，局部保存不接触该开关。
      await store.queueSettingsSave(onlyChanged ? payload : {
        ...payload, get undo_enabled() { return store.undoEnabled; },
      });
      markSaved(sent);
      paramsMsg.value = '已保存为默认生成参数';
      setTimeout(() => { if (revision === current) paramsMsg.value = ''; }, 2500);
    } catch (e) {
      paramsMsg.value = `保存失败:${(e as Error).message}`;
    } finally {
      saveParams.value = false;
    }
  }

  return {
    draft,
    dirty, tempLabel, topPLabel, ctxLabel, saveParams, paramsMsg, saveParamsNow,
  };
}
