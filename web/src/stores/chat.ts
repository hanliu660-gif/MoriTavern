// 聊天 store:会话/消息/流式生成(SSE)/swipe/重发/重生成、Token 统计、mvu 变量树、
// SSE 事件日志采集、会话压缩与聊天导入导出。
// 从 store.ts 按领域拆分。eventLog 留在本 store:SSE 事件采集是聊天流基础设施
// 。跨 store 引用(currentCharacterId /
// 生成参数 / agentPanelOpen)均在动作或回调运行时解析,setup 阶段不实例化其他 store。
import { useComposerDraftsStore } from './composerDrafts';
import { defineStore } from 'pinia';
import { ref, watch } from 'vue';
import * as api from '../api';
import { broadcastCardEvent, broadcastMvuUpdate } from '../utils/sandboxBroadcast';
import {
  hasOutboundHookRunner,
  resolveOutboundHookReasoningEffort,
  runRegisteredOutboundHooks,
} from '../utils/sandboxOutboundBridge';
import { getActiveInjectedPromptsPayload, pruneOnceInjectedPrompts } from '../utils/tavernInjectedPrompts';
// SSE 事件纯函数化 + mvu 状态纯函数(经 '../api' 类型依赖)
import { idleAgent, reduceSseEvent } from '../sseReducer';
import { replayMvuVariables, withInitVarSeed } from '../mvu/mvuStore';
import type { MvuVars } from '../mvu/mvuStore';
import { emptyVariables } from '../mvu/variables';
import type { AgentActivity, UiMessage } from '../sseReducer';
import { createChatStreamService } from '../chatStreamService';
import { saveExportFile, type ExportResult } from '../exportFile';
import { createChatSelection } from './chatSelection';
import type { ApiEventLogEntry } from '../devTools';
import { useGenSettingsStore } from './genSettings';
import { useUiPrefsStore } from './uiPrefs';
// 当前角色 id 与事件上报口经回调桥取用(M5 断环:避免 chat → character 顶层依赖)。
// owner 仍是 character / chat 自身,见 storeBridge.ts 纪律说明。
import { currentCharacterIdValue } from './storeBridge';
import { canReplaceGreeting, GREETING_PROTECTED } from './chatGreeting';
import { createChatMvuOps } from './chatMvu';
import { createChatMessageOps } from './chatMessageOps';

const chatStream = createChatStreamService({
  streamChat: api.streamChat,
  stopChat: api.stopChat,
});

/** 聊天档位持久化(RPFLOW):刷新/重启后保持上次选择的 deep/agent,避免静默回落 fast */
const AGENT_MODE_KEY = 'kedai.agent-mode.v1';
const AGENT_MODES: api.AgentMode[] = ['fast', 'deep', 'agent'];
function readPersistedAgentMode(): api.AgentMode {
  try {
    const v = localStorage.getItem(AGENT_MODE_KEY);
    if (v && (AGENT_MODES as string[]).includes(v)) return v as api.AgentMode;
  } catch {
    /* localStorage 不可用/损坏:回退默认 fast */
  }
  return 'fast';
}

export const useChatStore = defineStore('app.chat', () => {
  // ===== 状态 =====
  const messages = ref<UiMessage[]>([]);
  const generating = ref(false);
  const agent = ref<AgentActivity>(idleAgent());
  const lastUsage = ref<api.TokenUsage | null>(null);
  const contextTokens = ref(0);
  const agentMode = ref<api.AgentMode>(readPersistedAgentMode());
  // 档位变更即持久化(损坏/不可写时静默忽略,仅本会话内生效)
  watch(agentMode, (v) => {
    try {
      localStorage.setItem(AGENT_MODE_KEY, v);
    } catch {
      /* 忽略 */
    }
  });
  /** 缓存命中率连续为 0 的次数(连续两次为 0 则隐藏命中率显示) */
  const cacheZeroStreak = ref(0);
  /** 当前会话累计 token(后端接口返回) */
  const sessionTotalTokens = ref(0);
  /** 全局累计 token(后端接口返回) */
  const globalTotalTokens = ref(0);
  type TotalState = 'idle' | 'loading' | 'ready' | 'error';
  const sessionTotalState = ref<TotalState>('idle');
  const globalTotalState = ref<TotalState>('idle');
  let totalRequest = 0;

  function resetSessionTotal() {
    ++totalRequest;
    sessionTotalTokens.value = 0;
    sessionTotalState.value = 'idle';
    if (globalTotalState.value === 'loading') globalTotalState.value = 'idle';
  }
  /** mvu 变量树(stat_data/display_data/delta_data/schema/initialized_lorebooks),随历史回放与消息更新 */
  const mvuVariables = ref<MvuVars>(emptyVariables());
  /** 当前角色 [InitVar] 初始变量(按条目 comment 保存原文,由 mvu 模块收集) */
  const initVarEntries = ref<Record<string, string>>({});
  /** SSE 事件日志(前端采集,cap 500 丢最旧;事件监控面板数据源) */
  const eventLog = ref<ApiEventLogEntry[]>([]);
  /** 停止生成进行中(SENDFIX-2):点停止后保持到服务端 interrupted 终态到达或兜底超时。
   *  期间发送入口禁用——此前本地立即复位生成态存在约 2 秒可发送窗口,窗口内重发会被
   *  后端 409「该会话正在生成中」拒掉,消息与输入文本被静默吞掉。 */
  const stopping = ref(false);
  /** 最近一次发送/生成失败(SENDFIX-1):对话区错误条数据源。
   *  `rejected=true` = HTTP 层未受理(原文由输入框保留,无重试按钮);
   *  `rejected=false` = 生成期失败(消息已落库,`retryable` 时可「重试」重发)。 */
  const lastError = ref<{
    code: string;
    message: string;
    retryable: boolean;
    rejected: boolean;
    at: number;
  } | null>(null);

  /** 停止兜底时长:服务端终态迟迟未达(流已断/后端异常)时本地收尾,避免「停止中」卡死 */
  const STOP_FALLBACK_MS = 6000;
  let stopFallbackTimer: ReturnType<typeof setTimeout> | null = null;
  /** 活跃流代际序号:切角/新建会话/主动断流递增,丢弃旧流残留 SSE 事件防串台 */
  let activeStreamSeq = 0;
  /** 重发/重生成时间线写锁:防连点重入导致截断与发流交错 */
  let timelineMutationLock = false;
  let completionRefresh: { revision: number; done: Promise<void> } | undefined;

  /** 清掉停止兜底计时器(终态到达或新一轮生成时调用) */
  function clearStopFallback(): void {
    if (stopFallbackTimer !== null) {
      clearTimeout(stopFallbackTimer);
      stopFallbackTimer = null;
    }
  }

  /** 主动中止当前活跃流并递增流序号(切角色/新建会话用,防旧流回流污染新上下文) */
  function abortActiveStream(notifyBackend = false): void {
    activeStreamSeq += 1;
    const sid = currentSessionId.value;
    if (notifyBackend && (generating.value || stopping.value) && sid) {
      void chatStream.stop(sid).catch(() => {});
    }
    chatStream.abortLocal();
    clearStopFallback();
    generating.value = false;
    stopping.value = false;
  }

  /** 兼容别名:切角色卡时若处于生成或停止中,立即中断流并通知后端 */
  function abortForCharacterSwitch(): void {
    if (!generating.value && !stopping.value) return;
    abortActiveStream(true);
  }

  /** 关闭错误条(用户主动 dismiss;新一轮发送/成功 finish 也会自动清) */
  function dismissLastError(): void {
    lastError.value = null;
  }

  // ===== 会话管理 =====
  const {
    currentSessionId, sessions, chatRevision, loadingHistory, chatUnavailable, chatLoadFailure,
    beginCharacterSelection, finishCharacterSelection, moveTo, loadSessions, loadHistory, switchSession,
    createSession, isCreatedTarget,
  } = createChatSelection({
    generating: () => generating.value,
    hasMessages: () => messages.value.length > 0,
    reset() {
      abortActiveStream(true);
      timelineMutationLock = false;
      messages.value = [];
      lastUsage.value = null;
      lastError.value = null;
      contextTokens.value = 0;
      resetSessionTotal();
      cacheZeroStreak.value = 0;
      mvuVariables.value = emptyVariables();
      agent.value = idleAgent();
      useUiPrefsStore().resetAgentPanelAutoSuppress();
    },
    apply(history) {
      const variables = withInitVarSeed(replayMvuVariables(history), initVarEntries.value);
      messages.value = history.map(m => ({ ...m, streaming: false }));
      mvuVariables.value = variables;
      broadcastMvuUpdate(variables);
      void updateContextTokens(history);
      const id = currentSessionId.value;
      if (id) {
        void loadTokenTotals(id);
        void restoreAgentTrace(id);
      }
    },
  });

  async function newSession(greetingIndex = 0): Promise<void> {
    if (!timelineMutationLock) await createSession(greetingIndex);
  }

  async function switchGreeting(greetingIndex: number, greetings: readonly string[] = []): Promise<void> {
    const sid = currentSessionId.value;
    const cid = currentCharacterIdValue();
    if (chatUnavailable.value) return;
    if (!cid || !sid) throw new Error('请先为当前角色新建会话，再重试更换开场。');
    if (generating.value || timelineMutationLock) throw new Error('请等待当前操作完成后重试。');
    if (!canReplaceGreeting(messages.value, greetings)) throw new Error(GREETING_PROTECTED);
    if (!Number.isInteger(greetingIndex) || !greetings[greetingIndex]) throw new Error('该开场已不可用，请重新选择。');
    const revision = chatRevision.value;
    timelineMutationLock = true;
    try {
      const response = await api.regreetSession(sid, greetingIndex, {
        expected_character_id: cid,
        expected_message_count: messages.value.length,
        expected_last_message_id: messages.value.at(-1)?.id ?? null,
      });
      if (chatRevision.value !== revision || currentSessionId.value !== sid || currentCharacterIdValue() !== cid) {
        throw new Error('会话已切换，已停止后续操作。');
      }
      if (response?.ok !== true) throw new Error('更换开场未获确认，请刷新会话后重试。');
      const active = moveTo(sid, true);
      await loadHistory(sid);
      if (active !== chatRevision.value || chatUnavailable.value || !messages.value.length) {
        throw new Error('未能确认新开场，请刷新会话后核对。');
      }
      broadcastCardEvent('message_swiped', 0);
    } finally {
      if (revision === chatRevision.value) timelineMutationLock = false;
    }
  }

  /**
   * 恢复角色扮演模式的 Agent 记录(只读):读 agent_sessions + tool_calls,
   * 把工具调用列表回填到 agent.value(状态置 done,历史记录不会处于 running)。
   * 无记录 / 请求失败时保持空闲态,不阻断聊天主流程。
   *
   * 非空闲**终态**必须保留(SENDFIX-1):旧判据「trace 缺失或工具列表为空」一律空闲化,
   * 会把刚由 error 事件写入的错误态在历史回拉瞬间擦掉——界面表现为「消息发出后
   * 什么都没发生」。在途态(planning/executing/tool_call,如进程被杀后的残留行)
   * 仍按旧口径空闲化,避免幽灵「执行中」。
   */
  async function restoreAgentTrace(sessionId: string): Promise<void> {
    const seq = activeStreamSeq;
    try {
      const trace = await api.fetchAgentTrace(sessionId);
      // 会话已切换或后台延迟归档正在推送实时事件:不得用旧快照覆写当前面板状态
      if (seq !== activeStreamSeq || currentSessionId.value !== sessionId || agent.value.archiving || generating.value) return;
      const failed = trace?.state === 'error' || trace?.state === 'interrupted';
      if (!trace || (!failed && trace.tool_calls.length === 0)) {
        agent.value = idleAgent();
        return;
      }
      const base = idleAgent();
      base.phase = trace.state === 'idle' ? 'finished' : trace.state;
      if (trace.state === 'error') base.stepText = '执行出错';
      if (trace.state === 'interrupted') base.stepText = '已中断';
      base.toolCalls = trace.tool_calls.map((c) => ({
        // UI 稳定键(callKey)用落库行 id(codex 复审 P1-2):此前不映射 callId,
        // 同名历史调用会一起退化到 `name#0` 共享 undoBusy/undoneKeys——点其中一张
        // 会把另一张也标成「已回退」。行 id 仅作前端键,不冒充线上 call_id。
        callId: c.id,
        name: c.name,
        input: c.input,
        output: c.output,
        status: 'done' as const,
        origin: c.origin,
        // 批 D-1:历史重载后仍按快照绑定精确匹配「回退到此处」
        //(旧记录无该字段 → undefined,按钮禁用并解释,不伪造对应)
        snapshotId: c.snapshot_id ?? undefined,
      }));
      agent.value = base;
    } catch {
      // 静默:Agent 记录是辅助展示,失败保持空闲态
    }
  }

  /** 两项累计独立读写，迟到的刷新不得重置新一次请求或其他会话的显示。 */
  async function loadTokenTotals(sessionId?: string): Promise<void> {
    const sid = sessionId ?? currentSessionId.value;
    if (sid !== currentSessionId.value) return;
    const revision = chatRevision.value;
    const request = ++totalRequest;
    const active = () => request === totalRequest && revision === chatRevision.value && sid === currentSessionId.value;
    async function read(state: typeof sessionTotalState, total: typeof globalTotalTokens, fetchValue: () => Promise<number>) {
      state.value = 'loading';
      try {
        const result = await fetchValue();
        if (!active()) return;
        total.value = result;
        state.value = 'ready';
      } catch {
        if (active()) state.value = 'error';
      }
    }
    if (!sid) sessionTotalState.value = 'idle';
    await Promise.all([
      sid && read(sessionTotalState, sessionTotalTokens, () => api.getSessionTotalTokens(sid)),
      read(globalTotalState, globalTotalTokens, () => api.getGlobalTotalTokens()),
    ]);
  }

  const { applyMvuUpdate, recalculateMvuAfterEdit, replaceMvuVariables, rollbackMvuToMessages } = createChatMvuOps({
    currentSessionId,
    chatRevision,
    chatUnavailable,
    messages,
    mvuVariables,
    initVarEntries,
  });

  async function updateContextTokens(msgs: Array<{ role: string; content: string }>): Promise<void> {
    const revision = chatRevision.value;
    const expectSessionId = currentSessionId.value;
    try {
      const count = await api.countTokens(msgs);
      // 迟到守卫:等待期间切了会话则丢弃(计数属于旧会话的消息集)
      if (revision !== chatRevision.value || currentSessionId.value !== expectSessionId) return;
      contextTokens.value = count;
    } catch {
      /* 忽略 */
    }
  }

  // ===== 发送与流式生成 =====
  /** 发送一条用户消息;返回 HTTP 层受理结果——未受理时调用方(ChatInput)保留用户草稿 */
  async function sendMessage(text: string, attachments: api.ChatAttachment[] = []): Promise<api.SendOutcome> {
    const cid = currentCharacterIdValue();
    if (!cid || generating.value || timelineMutationLock || chatUnavailable.value) return { accepted: false };

    // 无会话时先新建(后端注入开场白,保证角色上下文完整)
    if (!currentSessionId.value) {
      const target = await createSession();
      if (!isCreatedTarget(target) || generating.value || timelineMutationLock) return { accepted: false };
    }

    messages.value.push({ id: -Date.now(), role: 'user', content: text, extra: {}, streaming: false });
    broadcastCardEvent('message_sent', messages.value.length - 1);
    return startStream(text, { attachments });
  }

  /** 群聊「让下一位角色接话」：不插空用户气泡，直接让下一位群成员发言 */
  async function triggerGroupReply(): Promise<api.SendOutcome> {
    const cid = currentCharacterIdValue();
    if (!cid || !currentSessionId.value || generating.value || timelineMutationLock || chatUnavailable.value) return { accepted: false };
    return startStream('', { groupTrigger: true });
  }

  /** 发起流式生成(用户消息已就位时不重复 push,供「编辑后重发」复用) */
  async function startStream(text: string, opts?: Parameters<typeof startTimelineStream>[1]): Promise<api.SendOutcome> {
    if (timelineMutationLock) return { accepted: false };
    return startTimelineStream(text, opts);
  }

  async function startTimelineStream(
    text: string,
    opts: {
      resendMessageId?: number;
      regenerateAssistantId?: number;
      continueAssistantId?: number;
      /** 图像附件(仅常规发送路径;重发/重生成/续写不携带,见 ChatStreamPayload.attachments) */
      attachments?: api.ChatAttachment[];
      /** 群聊角色接话触发标记(Phase 4.1) */
      groupTrigger?: boolean;
    } = {},
  ): Promise<api.SendOutcome> {
    const cid = currentCharacterIdValue();
    if (!cid || generating.value || chatUnavailable.value) return { accepted: false };
    if (!currentSessionId.value) {
      const target = await createSession();
      if (!isCreatedTarget(target) || generating.value || timelineMutationLock) return { accepted: false };
    }

    // 新一轮尝试:清掉上一轮错误条(成功 finish 也会清,见 onSseEvent)
    lastError.value = null;
    generating.value = true;
    const genType = opts.regenerateAssistantId
      ? 'regenerate'
      : opts.continueAssistantId
        ? 'continue'
        : 'normal';
    broadcastCardEvent('generation_started', genType, {}, false);
    agent.value = { ...idleAgent(), phase: 'planning', stepText: '计划中…' };
    // 普通生成保持阅读布局，只有手动查看或新的单次确认才展开诊断。
    const genSettings = useGenSettingsStore();
    const effort = useUiPrefsStore().reasoningEffort;
    const injectedPrompts = getActiveInjectedPromptsPayload();
    const streamSeq = ++activeStreamSeq;
    const streamSid = currentSessionId.value;
    const basePayload: api.ChatStreamPayload = {
      session_id: streamSid ?? undefined,
      character_id: cid,
      message: text,
      agent_mode: agentMode.value,
      temperature: genSettings.temperature,
      top_p: genSettings.topP,
      max_tokens: genSettings.maxTokens,
      resend_message_id: opts.resendMessageId,
      regenerate_assistant_id: opts.regenerateAssistantId,
      continue_assistant_id: opts.continueAssistantId,
      attachments: opts.attachments,
      group_trigger: opts.groupTrigger ? true : undefined,
      reasoning_effort: effort === 'auto' ? undefined : effort,
      injected_prompts: injectedPrompts.length > 0 ? injectedPrompts : undefined,
    };

    // 零密钥出站发包钩子桥：仅当存在已启动的沙箱脚本且处于主 RP 聊天模式（无附件/非工具循环）时，
    // 先向后端只读预构建零密钥 messages[]，在隔离沙箱依次跑 CHAT_COMPLETION_PROMPT_READY（呼噜呼噜）
    // 与虚拟 window.fetch（双马尾/卢克之光），再随 outbound_override 交给 Rust 后端持密钥发包。
    if (
      streamSid &&
      (agentMode.value === 'fast' || agentMode.value === 'deep') &&
      (!opts.attachments || opts.attachments.length === 0) &&
      hasOutboundHookRunner()
    ) {
      try {
        const prepared = await api.prepareOutboundChat({
          session_id: streamSid,
          character_id: cid,
          message: text,
          agent_mode: agentMode.value,
          temperature: genSettings.temperature,
          top_p: genSettings.topP,
          max_tokens: genSettings.maxTokens,
          resend_message_id: opts.resendMessageId,
          regenerate_assistant_id: opts.regenerateAssistantId,
          continue_assistant_id: opts.continueAssistantId,
          group_trigger: opts.groupTrigger ? true : undefined,
          reasoning_effort: effort === 'auto' ? undefined : effort,
          injected_prompts: injectedPrompts.length > 0 ? injectedPrompts : undefined,
        });
        if (streamSeq !== activeStreamSeq || currentSessionId.value !== streamSid) {
          return { accepted: false, code: 'aborted' };
        }
        if (prepared?.ok && Array.isArray(prepared.messages) && prepared.messages.length > 0) {
          const hookRes = await runRegisteredOutboundHooks(
            {
              session_id: streamSid,
              gen_type: genType,
              model: prepared.model,
              chat_completion_source: prepared.chat_completion_source,
              preset_name: prepared.preset_name,
              messages: prepared.messages,
              temperature: prepared.temperature,
              top_p: prepared.top_p,
              max_tokens: prepared.max_tokens,
              stream: prepared.stream,
              reasoning_effort: prepared.reasoning_effort ?? null,
            },
            2500,
          );
          if (streamSeq !== activeStreamSeq || currentSessionId.value !== streamSid) {
            return { accepted: false, code: 'aborted' };
          }
          if (
            hookRes?.ok &&
            hookRes.modified &&
            hookRes.payload &&
            Array.isArray(hookRes.payload.messages) &&
            hookRes.payload.messages.length > 0
          ) {
            const p = hookRes.payload;
            const ov: api.OutboundOverridePayload = {
              source_revision: prepared.source_revision,
              messages: p.messages as Array<{ role: string; content: unknown }>,
              omit_stream_options: hookRes.fetchHooked || hookRes.promptHooked,
              skip_builtin_route_guard: hookRes.fetchHooked,
            };
            if (typeof p.temperature === 'number' && Number.isFinite(p.temperature)) {
              ov.temperature = p.temperature;
            }
            if (typeof p.top_p === 'number' && Number.isFinite(p.top_p)) {
              ov.top_p = p.top_p;
            }
            if (typeof p.max_tokens === 'number' && Number.isFinite(p.max_tokens) && p.max_tokens > 0) {
              ov.max_tokens = Math.trunc(p.max_tokens);
            }
            const resolvedEffort = resolveOutboundHookReasoningEffort(p, hookRes.fetchHooked);
            if (resolvedEffort !== undefined) {
              ov.reasoning_effort = resolvedEffort;
            }
            basePayload.outbound_override = ov;
          }
        }
      } catch (err) {
        console.warn('[mori-outbound-hook] 零密钥出站钩子回退原样发送:', err);
      }
    }

    // 即使发包钩子拒绝或抛错，切换后的旧调用也不能走回退发送。
    if (streamSeq !== activeStreamSeq || currentSessionId.value !== streamSid || currentCharacterIdValue() !== cid) {
      return { accepted: false, code: 'aborted' };
    }
    const outcome = await chatStream.start(
      basePayload,
      (event) => {
        if (streamSeq !== activeStreamSeq || currentSessionId.value !== streamSid) return;
        onSseEvent(event);
      },
    );
    // HTTP 层未受理(400/409/网络不可达等):仅全新发送时原文留在输入框(rejected=true),
    // 重生成/继续/重发原文不在输入框,应标 rejected=false 且允许直接点「重试」。
    // 若为主动取消/切流(aborted)或已切到新流,则静默收尾不弹红条。
    if (!outcome.accepted && streamSeq === activeStreamSeq) {
      generating.value = false;
      stopping.value = false;
      if (outcome.code !== 'aborted') {
        const isNewSend = !opts.resendMessageId && !opts.regenerateAssistantId && !opts.continueAssistantId && !opts.groupTrigger;
        lastError.value = {
          code: outcome.code ?? `http_${outcome.status ?? 0}`,
          message: outcome.message ?? '发送未被受理',
          retryable: !isNewSend,
          rejected: isNewSend,
          at: Date.now(),
        };
      }
    }
    return outcome;
  }

  // 重发采用新分支保护原线。重生成与续写均由持锁的时间线操作启动流。
  const { resendMessage, regenerateMessage, continueMessage, forkFromMessage, swipeMessage } = createChatMessageOps({
    currentSessionId,
    chatRevision,
    chatUnavailable,
    messages,
    generating,
    mvuVariables,
    initVarEntries,
    isTimelineLocked: () => timelineMutationLock || chatUnavailable.value,
    setTimelineLocked: (locked) => {
      timelineMutationLock = locked;
    },
    loadHistory,
    loadSessions,
    switchSession,
    updateContextTokens,
    rollbackMvuToMessages,
    startStream: startTimelineStream,
  });

  /** 重命名会话标题并原地刷新当前会话列表 */
  async function renameSession(sessionId: string, title: string): Promise<api.SessionInfo | null> {
    const clean = title.trim();
    if (!sessionId || !clean || chatUnavailable.value) return null;
    const revision = chatRevision.value;
    const res = await api.renameSession(sessionId, clean);
    if (revision !== chatRevision.value) return res.session;
    const idx = sessions.value.findIndex((s) => s.id === sessionId);
    if (idx >= 0) {
      sessions.value[idx] = { ...sessions.value[idx], ...res.session };
    }
    return res.session;
  }

  /** 删除指定会话：刷新会话列表；若删掉的是当前会话，则自动切到剩余首条或为当前角色新建空会话 */
  async function deleteSession(sessionId: string): Promise<boolean> {
    if (!sessionId || generating.value || timelineMutationLock) return false;
    const owner = chatRevision.value;
    timelineMutationLock = true;
    try {
      // 生成结束后的同会话回拉可以等待。初次恢复、切换中或回拉失败时不能执行删除。
      const refresh = completionRefresh;
      if (refresh && refresh.revision === chatRevision.value && loadingHistory.value) {
        await refresh.done;
        if (chatRevision.value !== refresh.revision) return false;
      }
      if (chatUnavailable.value || generating.value) return false;
      await api.deleteSession(sessionId);
      useComposerDraftsStore().removeChatDrafts({ sessionId });
      if (owner !== chatRevision.value) return true;
      const cid = currentCharacterIdValue();
      const wasCurrent = currentSessionId.value === sessionId;
      const revision = wasCurrent ? moveTo(null, true) : chatRevision.value;
      broadcastCardEvent('chat_deleted', sessionId);
      sessions.value = sessions.value.filter(s => s.id !== sessionId);
      if (!cid) {
        if (wasCurrent) finishCharacterSelection(revision);
        return true;
      }
      try {
        await loadSessions(cid);
        if (wasCurrent && chatRevision.value === revision && currentCharacterIdValue() === cid) {
          finishCharacterSelection(revision);
          if (sessions.value.length) await switchSession(sessions.value[0].id);
          else await createSession();
        }
      } catch {
        if (wasCurrent) finishCharacterSelection(revision, '会话已删除，但刷新会话失败，请重试');
        else if (chatRevision.value === revision) useUiPrefsStore().dataLoadError = '会话已删除，但刷新会话失败，请重新打开会话列表';
      }
      return true;
    } finally {
      if (owner === chatRevision.value) timelineMutationLock = false;
    }
  }

  /** 设置 Agent 模式(fast/deep/agent;进请求体 agent_mode,见 sendMessage) */
  function setAgentMode(mode: api.AgentMode): void {
    if (AGENT_MODES.includes(mode)) agentMode.value = mode;
  }

  /** 清空事件日志(开发工具面板「清空」按钮;采集口 onSseEvent 见下)。 */
  function clearEventLog(): void {
    eventLog.value = [];
  }

  function onSseEvent(event: api.SseEvent): void {
    // 其他会话的确认或回执不得记入当前诊断，也不能更改当前待确认操作。
    if ((event.type === 'tool_authorization_required' || event.type === 'tool_authorization_resolved') &&
        event.session_id && event.session_id !== currentSessionId.value) return;
    // 事件日志采集(阶段六 6c):全部 SSE 事件(含本地合成事件,如 stop/interrupted)
    // 流经本入口,在此一次性采集;cap 500 丢最旧,带当前会话上下文便于面板过滤。
    eventLog.value.push({
      ts: Date.now(),
      session_id: currentSessionId.value ?? '',
      event,
    });
    if (eventLog.value.length > 500) eventLog.value.splice(0, eventLog.value.length - 500);
    // 终态事件:清「停止中」与兜底计时器(SENDFIX-2;服务端 interrupted 到达即收尾)
    if (event.type === 'finish' || event.type === 'interrupted' || event.type === 'error') {
      stopping.value = false;
      clearStopFallback();
      pruneOnceInjectedPrompts();
    }
    // 失败可见性(SENDFIX-1):错误终态落错误条(对话区渲染 + 可重试入口),
    // 成功 finish 清掉上一轮错误;其余事件不动错误条。
    if (event.type === 'error') {
      lastError.value = {
        code: event.code,
        message: event.message,
        retryable: event.retryable,
        rejected: false,
        at: Date.now(),
      };
    } else if (event.type === 'finish') {
      lastError.value = null;
    }
    // 事件语义处理在 sseReducer.ts(reduceSseEvent 纯函数);此处仅应用变更到响应式状态
    const changes = reduceSseEvent(
      {
        agent: agent.value,
        messages: messages.value,
        generating: generating.value,
        lastUsage: lastUsage.value,
        contextTokens: contextTokens.value,
        mvuVariables: mvuVariables.value,
      },
      event,
    );
    if (changes.generating !== undefined) generating.value = changes.generating;
    if (changes.lastUsage !== undefined) {
      lastUsage.value = changes.lastUsage;
      // 缓存命中率跟踪:连续两次为 0 则隐藏显示
      const u = changes.lastUsage;
      if (u && u.prompt_tokens > 0) {
        const hit = u.prompt_cache_hit_tokens ?? 0;
        if (hit === 0) {
          cacheZeroStreak.value += 1;
        } else {
          cacheZeroStreak.value = 0;
        }
      }
    }
    if (changes.contextTokens !== undefined) contextTokens.value = changes.contextTokens;
    if (changes.mvuVariables) mvuVariables.value = changes.mvuVariables;
    if (changes.applyMvuOn) void applyMvuUpdate(changes.applyMvuOn);
    if (event.type === 'finish') {
      const lastIdx = Math.max(0, messages.value.length - 1);
      broadcastCardEvent('message_received', lastIdx, 'normal');
      broadcastCardEvent('generation_ended', lastIdx);
    } else if (event.type === 'interrupted') {
      broadcastCardEvent('generation_stopped');
      broadcastCardEvent('generation_ended', Math.max(0, messages.value.length - 1));
    }
    if (changes.reloadHistory && currentSessionId.value) {
      const refresh = { revision: chatRevision.value, done: loadHistory(currentSessionId.value) };
      completionRefresh = refresh;
      void refresh.done.finally(() => {
        if (completionRefresh === refresh) completionRefresh = undefined;
      });
    }
    if (
      event.type === 'step' &&
      (event.step === '归档与词条同步完成' || event.step === '归档未完成') &&
      currentSessionId.value
    ) {
      void loadTokenTotals(currentSessionId.value);
    }
  }

  /**
   * 停止生成(SENDFIX-2):只通知后端并进入「停止中」,保持生成态与服务端 interrupted
   * 终态对齐;超时兜底本地收尾,避免服务端异常时「停止中」卡死。
   * 旧实现本地立即复位生成态并中止流,存在约 2 秒可发送窗口——窗口内重发会被后端
   * 409「该会话正在生成中」拒掉,且失败无提示,消息与输入被静默吞掉。
   */
  function stop(): void {
    if (!generating.value || stopping.value) return;
    stopping.value = true;
    void chatStream.stop(currentSessionId.value)
      .catch((e) => console.warn('通知后端停止生成失败', e));
    clearStopFallback();
    stopFallbackTimer = setTimeout(() => {
      stopFallbackTimer = null;
      if (!stopping.value) return;
      // 兜底:中止本地流 + 本地合成中断终态(仅服务端终态未达的异常路径)
      chatStream.abortLocal();
      onSseEvent({ type: 'interrupted' });
    }, STOP_FALLBACK_MS);
  }

  // ===== 会话压缩(阶段借鉴 harness) =====

  // 手动压缩当前会话历史:调用后端摘要,成功后刷新历史展示。
  // 模式为 off 时后端拒绝;历史不足时返回 compacted=false(前端给出对应提示)。
  async function compactCurrentChat(): Promise<{ compacted: boolean }> {
    const sid = currentSessionId.value;
    if (!sid || chatUnavailable.value || generating.value || timelineMutationLock) {
      throw new Error('当前无可用会话,无法压缩');
    }
    const revision = chatRevision.value;
    const res = await api.compactChat(sid);
    if (res.compacted && revision === chatRevision.value && !chatUnavailable.value) {
      await loadHistory(sid);
    }
    return res;
  }

  // 撤销压缩:清除摘要行恢复完整原文历史,成功后刷新历史展示。
  async function clearCurrentCompaction(): Promise<{ cleared: boolean }> {
    const sid = currentSessionId.value;
    if (!sid || chatUnavailable.value || generating.value || timelineMutationLock) {
      throw new Error('当前无可用会话,无法恢复');
    }
    const revision = chatRevision.value;
    const res = await api.clearCompactChat(sid);
    if (res.cleared && revision === chatRevision.value && !chatUnavailable.value) {
      await loadHistory(sid);
    }
    return res;
  }

  // ===== 消息编辑与清空 =====

  /** 删除一条消息(同步后端)。负 id 为未落库的临时气泡(如中断残留),仅本地移除;
   *  正 id 须等待服务端删除成功后再移除本地消息,避免删除失败后刷新复活(P1-3)。 */
  async function removeMessage(id: number): Promise<void> {
    const sid = currentSessionId.value;
    const revision = chatRevision.value;
    if (!sid || generating.value || chatUnavailable.value || timelineMutationLock) return;
    if (id > 0) {
      await api.deleteMessage(sid, id);
    }
    if (revision !== chatRevision.value || currentSessionId.value !== sid || chatUnavailable.value) return;
    const deletedIdx = messages.value.findIndex((m) => m.id === id);
    messages.value = messages.value.filter((m) => m.id !== id);
    mvuVariables.value = withInitVarSeed(replayMvuVariables(messages.value), initVarEntries.value);
    broadcastMvuUpdate(mvuVariables.value);
    if (deletedIdx >= 0) broadcastCardEvent('message_deleted', deletedIdx);
  }

  /** 编辑一条消息内容 */
  async function updateMessage(id: number, content: string): Promise<void> {
    const sid = currentSessionId.value;
    const revision = chatRevision.value;
    if (!sid || generating.value || chatUnavailable.value || timelineMutationLock) return;
    const updated = await api.updateMessage(sid, id, content);
    if (revision !== chatRevision.value || currentSessionId.value !== sid || chatUnavailable.value) return;
    const idx = messages.value.findIndex((m) => m.id === id);
    if (idx !== -1) {
      messages.value[idx].content = updated.content;
      messages.value[idx].extra = updated.extra;
      // 清除旧的宏展开显示文本:PUT 端点不重新生成 content_display,
      // 保留旧值会导致气泡继续显示编辑前的文本(下次 loadHistory 才会刷新)
      delete messages.value[idx].content_display;
      await recalculateMvuAfterEdit(sid, idx);
      if (revision !== chatRevision.value || currentSessionId.value !== sid || chatUnavailable.value) return;
      broadcastCardEvent('message_edited', idx);
      broadcastCardEvent('message_updated', idx);
    }
  }

  /** 清空当前会话 */
  async function clearCurrentChat(): Promise<void> {
    const sid = currentSessionId.value;
    const revision = chatRevision.value;
    if (!sid || generating.value || chatUnavailable.value || timelineMutationLock) return;
    await api.clearMessages(sid);
    if (revision !== chatRevision.value || currentSessionId.value !== sid || chatUnavailable.value) return;
    messages.value = [];
    contextTokens.value = 0;
    resetSessionTotal();
    cacheZeroStreak.value = 0;
    lastUsage.value = null;
    lastError.value = null;
    agent.value = idleAgent();
    mvuVariables.value = emptyVariables();
    broadcastMvuUpdate(mvuVariables.value);
    // 清空即回到空会话状态:恢复自动展开语义
    useUiPrefsStore().resetAgentPanelAutoSuppress();
  }

  /**
   * 导出当前会话(保存 JSON),返回含真实保存位置的 ExportResult。
   * 桌面版弹出系统保存对话框由用户选择导出位置;安卓写入 下载/MoriTavern;浏览器回退下载。
   */
  async function exportCurrentChat(): Promise<ExportResult> {
    const sid = currentSessionId.value;
    if (!sid || chatUnavailable.value) throw new Error('没有可导出的会话');
    const data = await api.exportChat(sid);
    const fileName = `kedai-export-${new Date().toISOString().replace(/[:.]/g, '-')}.json`;
    return saveExportFile(fileName, JSON.stringify(data, null, 2));
  }

  function setMessageGeneratedImages(sessionId: string, messageId: number, slots: unknown[]): void {
    if (currentSessionId.value !== sessionId || chatUnavailable.value) return;
    const hit = messages.value.find((m) => m.id === messageId);
    if (hit) {
      hit.extra = { ...(hit.extra ?? {}), generated_images: slots };
    }
  }

  return {
    currentSessionId,
    sessions,
    messages,
    loadingHistory,
    chatUnavailable,
    chatLoadFailure,
    chatRevision,
    beginCharacterSelection,
    finishCharacterSelection,
    generating,
    /** 停止生成进行中(SENDFIX-2):发送入口据此禁用并显示「停止中…」 */
    stopping,
    /** 最近一次发送/生成失败(SENDFIX-1):对话区错误条数据源 */
    lastError,
    dismissLastError,
    agent,
    lastUsage,
    contextTokens,
    agentMode,
    cacheZeroStreak,
    sessionTotalTokens,
    sessionTotalState,
    globalTotalTokens,
    globalTotalState,
    mvuVariables,
    initVarEntries,
    eventLog,
    clearEventLog,
    setAgentMode,
    loadSessions,
    newSession,
    switchGreeting,
    switchSession,
    loadHistory,
    loadTokenTotals,
    updateContextTokens,
    replaceMvuVariables,
    sendMessage,
    triggerGroupReply,
    startStream,
    resendMessage,
    regenerateMessage,
    continueMessage,
    forkFromMessage,
    renameSession,
    deleteSession,
    swipeMessage,
    onSseEvent,
    stop,
    abortActiveStream,
    abortForCharacterSwitch,
    compactCurrentChat,
    clearCurrentCompaction,
    removeMessage,
    updateMessage,
    setMessageGeneratedImages,
    clearCurrentChat,
    exportCurrentChat,
  };
});
