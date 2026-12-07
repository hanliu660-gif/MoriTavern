// 任务模式 store:顶层模式(roleplay/task)切换与持久化、任务列表/详情、
// 任务事件 SSE 订阅(WP5:取代原 1s REST 轮询与本地合成伪事件)。
// 从 store.ts 按领域拆分。依赖方向(M5 断环后):本 store 是依赖图汇点——
//   - appMode 是本 store 状态;genSettings 顶层 import 本 store 直读(loadSettings/
//     saveSettings 取覆盖层用),该边单向、不构成环,故未设 appMode 桥;
//   - 对 chat/genSettings/uiPrefs 的三处能力(事件上报 / 设置重载 / 界面偏好)
//     经回调桥(storeBridge.ts)调用。
//   整图因此无环(见 tools/check-arch.mjs)。
import { defineStore } from 'pinia';
import { ref, watch } from 'vue';
import * as api from '../api';
import { persistTaskAuthorizationTier as persistTier, taskAuthorizationTierState } from '../composables/useTaskAuthorizationTier';
import type { TaskFlowMode } from '../api/labels';
import {
  readDefaultAppMode,
  writeDefaultAppMode,
  type AppMode,
} from '../onboarding';
import {
  forgetTaskCaches,
  reloadSettings,
  uiPrefsBridge,
} from './storeBridge';
import {
  clearTaskTrace,
  loadTaskTrace,
  setTranscriptMode as setTaskTranscriptMode,
  useTaskTrace as taskTraceState,
} from '../composables/useTaskTrace';
import { clearTaskToolAuth, loadTaskToolAuthSnapshot } from '../composables/useTaskToolAuth';
import {
  persistAppModeValue,
  persistCurrentTaskId,
  persistTaskConnectionIdValue,
  persistTaskFlowIdsValue,
  persistTaskFlowIdValue,
  persistTaskFlowModeValue,
  persistTaskRunModeValue,
  readStoredAppMode,
  readStoredCurrentTaskId,
  readStoredTaskConnectionId,
  readStoredTaskFlowId,
  readStoredTaskFlowIds,
  readStoredTaskFlowMode,
  readStoredTaskRunMode,
} from './taskPrefs';
import { createTaskEventsController } from './taskEvents';

export const useTaskStore = defineStore('app.task', () => {
  // ===== 状态 =====
  /**
   * 执行轨迹状态(TMSHOW-2):模块级共享状态,本 store 只转发。
   * 逻辑主体(function 主体在 `composables/useTaskTrace`)不放在这里,
   * 因为本文件已在对 file-size ratchet 的基线内(只降不升)。
   */
  const traceState = taskTraceState();
  /** 顶层模式:roleplay = 角色扮演,task = 任务工作台;持久化到 localStorage */
  const appMode = ref<'roleplay' | 'task'>(readStoredAppMode());
  /**
   * 启动默认模式偏好(null = 未设,回退上面的粘性记忆)。
   * 由首启引导第一问或「综合设置 → 界面」写入;设了它则每次启动都进入该模式,
   * 会话内的临时切换只当次有效(见 onboarding.ts 的 DEFAULT_APP_MODE_KEY 注释)。
   */
  const defaultAppMode = ref<AppMode | null>(readDefaultAppMode(localStorage));
  /** 新建任务的执行模式(批次 4 六模式;持久化到 localStorage,写时经 watch) */
  const taskRunMode = ref<api.TaskRunMode>(readStoredTaskRunMode());
  /**
   * 新建任务**绑定的流程**(二维批次 5a;空串 = 跟随当前流程;持久化到 localStorage)。
   * 只在 custom 模式下由选择器改写;切到别的模式时不重置(用户切回来仍是原绑定)。
   */
  const taskFlowId = ref<string>(readStoredTaskFlowId());
  /**
   * **流程用法**(二维批次 7b;仅 custom 模式可见;持久化到 localStorage)。
   * force = 强制(老行为,忽略名单);compare = 对比(根流程照常跑 + 名单内流程可被模型调用)。
   */
  const taskFlowMode = ref<TaskFlowMode>(readStoredTaskFlowMode());
  /**
   * **对比模式的可调用流程名单**(二维批次 7b;仅 compare 时随请求下发;持久化到 localStorage)。
   * 顺序即用户勾选顺序 → 后端工具描述里的列举顺序(同一份名单两次运行文案一致)。
   */
  const taskFlowIds = ref<string[]>(readStoredTaskFlowIds());
  /**
   * **逐任务选用连接**(B 批 B1;空串 = 跟随设置的默认连接;持久化到 localStorage)。
   *
   * 与 `taskFlowId` 的关键差别:流程可跨机搬运,故引用失效不静默改绑;**任务是本机的**,
   * 连接引用只可能「本机已删除/停用」,而创建期后端就会 400 点名该连接——所以选择器
   * 在拉取到连接列表后**显式重置**失效引用并给一行提示(不静默;见 TaskConnectionSelect)。
   */
  const taskConnectionId = ref<string>(readStoredTaskConnectionId());
  const taskAuthorizationTier = taskAuthorizationTierState(); // 三档授权(2026-11-06)
  const tasks = ref<api.TaskRecord[]>([]);
  const currentTaskId = ref<string | null>(null);
  /** 当前任务详情(含子任务) */
  const currentTask = ref<api.TaskDetail | null>(null);
  /** 当前任务 token 累计(由详情带出的 usage_total;任务模式统计块数据源) */
  const currentTaskUsage = ref<api.TaskUsageTotal | null>(null);
  /** 全部任务 token 累计(任务模式「全局累计」) */
  const globalTaskUsage = ref<api.TaskUsageTotal | null>(null);
  /** 当前任务 LLM 调用记录(批次 3 L3 调用追踪面板;GET /api/tasks/{id}/calls) */
  const taskCalls = ref<api.TaskLlmCall[]>([]);
  /** 当前任务文件变更清单(批次 4c;GET /api/tasks/{id}/changes) */
  const taskFileChanges = ref<api.TaskFileChange[]>([]);
  /**
   * 最近一次**扫描未完整检出**的中文原因(批次 4b 的顶层字段;null = 无缺项)。
   * 与清单同生命周期:它描述的是**当前任务**的扫描边界,切任务即复位——
   * 「没有变更」「基线不可用」「扫描缺项」在 UI 上是三件不同的事,不可合并显示。
   */
  const taskChangesUndected = ref<string | null>(null);

  /**
   * 流式增量缓冲(批次 R4 任务模式流式输出):key = `${phase}:${step_index ?? ''}`,
   * 值为该调用已攒的正文增量。**delta 事件就地追加进本 Map,绝不走 contentSignature
   * 全量重拉链**(每 token 全量拉取 + stringify 不可行;delta 已由后端攒批节流)。
   * 对齐口径:llm_call 落库事件到达时清对应 key——delta 是暂态展示,权威数据以
   * task_llm_calls 落库行(loadTaskCalls 全量重拉)为准;delta_reset 事件(重试边界)
   * 也会清对应 key,防止两次尝试的正文在缓冲区拼接;切任务/删除任务全清。
   * 整表替换(而非原地 set)保持引用语义与既有状态一致,消费方 computed 依赖即刷新。
   */
  const liveBuffers = ref(new Map<string, string>());

  /** delta 缓冲 key(与后端 phase/step_index 透出契约一致;缺 phase 的事件不入缓冲) */
  function liveKey(phase: string, stepIndex?: number): string {
    return `${phase}:${stepIndex ?? ''}`;
  }

  /** 追加一条 delta 增量(仅当前任务;detail/phase 缺失视为旧服务端事件,忽略) */
  function appendLiveDelta(ev: api.TaskEvent): void {
    if (ev.task_id !== currentTaskId.value || !ev.detail || !ev.phase) return;
    const key = liveKey(ev.phase, ev.step_index);
    const next = new Map(liveBuffers.value);
    next.set(key, (next.get(key) ?? '') + ev.detail);
    liveBuffers.value = next;
  }

  /** 清某次调用的流式缓冲(llm_call 落库事件到达 = 该调用已有权威行) */
  function clearLiveDelta(phase: string, stepIndex?: number): void {
    const key = liveKey(phase, stepIndex);
    if (!liveBuffers.value.has(key)) return;
    const next = new Map(liveBuffers.value);
    next.delete(key);
    liveBuffers.value = next;
  }

  /** 清空全部流式缓冲(切任务/删除任务/任务终态让位) */
  function clearAllLiveDeltas(): void {
    if (liveBuffers.value.size === 0) return;
    liveBuffers.value = new Map();
  }

  /**
   * 最近一条 agent 状态详情(主/子 agent 状态迁移的简述文本)。
   *
   * 为什么需要:任务长时间执行时,工具循环的每轮进展只在事件里出现一次
   * (kind=agent_status,如「主 agent 调用工具 bash」),而面板只按详情刷新步骤区——
   * 用户看不到「它还在动」,只能看到一个不动的「执行中」,与真正挂死无法区分
   * (2026-09-18 实跑反馈:任务空转 70 秒期间界面无任何变化,用户手动停止)。
   * 此处保留最近一条并展示,把已有的后端事件变成可见进度。
   * 事件本身不落库(queue 事件不持久化),故切换任务/终态时清空,避免串台。
   */
  const lastAgentStatus = ref<string | null>(null);

  /** 任务详情/列表加载失败与事件流可观测状态(P0-6) */
  const taskLoadError = ref<string | null>(null);
  const taskListError = ref<string | null>(null);
  const taskEventsState = ref<'idle' | 'connecting' | 'connected' | 'reconnecting'>('idle');

  /** 记录一条 agent 状态(仅当前任务;detail 缺失视为旧服务端事件,忽略) */
  function setAgentStatus(ev: api.TaskEvent): void {
    if (ev.task_id !== currentTaskId.value) return;
    const detail = ev.detail?.trim();
    if (!detail) return;
    lastAgentStatus.value = detail;
  }

  function persistAppMode(): void {
    persistAppModeValue(appMode.value);
  }
  watch(taskRunMode, persistTaskRunModeValue);
  watch(taskFlowId, persistTaskFlowIdValue);
  watch(taskFlowMode, persistTaskFlowModeValue);
  watch(taskFlowIds, persistTaskFlowIdsValue, { deep: true });
  watch(taskConnectionId, persistTaskConnectionIdValue);
  watch(taskAuthorizationTier, persistTier);

  // ===== 新建任务参数写入(组件侧只读 + action 写入,避免 v-model 直改 store) =====
  function setTaskRunMode(mode: api.TaskRunMode): void {
    taskRunMode.value = mode;
  }
  function setTaskFlowId(id: string): void {
    taskFlowId.value = id;
  }
  function setTaskFlowMode(mode: TaskFlowMode): void {
    taskFlowMode.value = mode;
  }
  function setTaskFlowIds(ids: string[]): void {
    taskFlowIds.value = ids;
  }
  function setTaskConnectionId(id: string): void {
    taskConnectionId.value = id;
  }
  function setTaskAuthorizationTier(tier: api.TaskAuthorizationTier): void {
    taskAuthorizationTier.value = tier; // 三档授权(2026-11-06)
  }

  // ===== 加载(in-flight 合并防事件风暴) =====

  /**
   * 事件驱动刷新的内容签名(非响应式;multi/team 模式 agent_status/usage 事件高频,
   * 签名一致说明数据未变,跳过整体替换——引用不变则依赖该状态的 TaskBoard/AgentPanel/Sidebar
   * 零重渲染,避免「每次 SSE 事件 → 全量 patch + markdown 重跑」的卡顿链)。
   */
  let detailSignature = '';
  let listSignature = '';
  /** 内容签名:JSON 序列化(任务详情/列表规模在数十 KB 内,每次 <1ms);失败回退空串(总是替换,退化为旧行为)。
   *  纪律:必须全量序列化——plan 数组的 name/goal/status/result 全字段都在签名内,plan 模式
   *  逐步回写(status/result)与批准替换(goal/name)才会触发引用替换、面板实时更新;
   *  勿回退为字段子集签名(旧轮询期 taskDetailSig 只取 status,漏 result/goal 变更的形态)。 */
  function contentSignature(v: unknown): string {
    try {
      return JSON.stringify(v) ?? '';
    } catch {
      return '';
    }
  }

  /** 任务列表刷新:in-flight 期间的重复调用合并为结束后补一次(SSE 事件密集时不打爆接口) */
  let tasksInflight = false;
  let tasksPending = false;
  async function loadTasks(): Promise<void> {
    if (tasksInflight) {
      tasksPending = true;
      return;
    }
    tasksInflight = true;
    try {
      do {
        tasksPending = false;
        try {
          const list = await api.listTasks();
          taskListError.value = null;
          // 内容签名去重:列表未变时保持原引用(侧栏任务列表零重渲染)
          const sig = contentSignature(list);
          if (sig !== listSignature) {
            listSignature = sig;
            tasks.value = list;
          }
        } catch (e) {
          console.error('加载任务列表失败', e);
          taskListError.value = `加载任务列表失败：${(e as Error).message ?? e}`;
        }
      } while (tasksPending);
    } finally {
      tasksInflight = false;
    }
  }

  /** 全局 token 累计刷新:同款 in-flight 合并(usage 事件高频) */
  let usageTotalInflight = false;
  let usageTotalPending = false;
  async function loadGlobalTaskUsage(): Promise<void> {
    if (usageTotalInflight) {
      usageTotalPending = true;
      return;
    }
    usageTotalInflight = true;
    try {
      do {
        usageTotalPending = false;
        try {
          globalTaskUsage.value = await api.getTaskUsageTotal();
        } catch (e) {
          console.error('加载任务 token 累计失败', e);
        }
      } while (usageTotalPending);
    } finally {
      usageTotalInflight = false;
    }
  }

  /** 任务详情刷新:按 task_id 的 in-flight 合并——同 id 请求进行中时,事件驱动的
   *  重复刷新只记录一次「待重放」意图,请求结束后补发一次,不叠加并发请求;
   *  响应与现状签名一致时跳过赋值(数据未变,引用保持,面板零重渲染)。
   *  合并调用方**等待同一个 Promise**并拿到真实结果:旧实现立即 return true,
   *  会让 selectTask 误判成功,在途请求随后失败时不再回退(2026-10-24 C-2-0)。 */
  const detailInflight = new Map<string, Promise<boolean>>();
  const detailReloadPending = new Set<string>();
  /** 每个 id 最近一次详情加载失败的消息(selectTask 回退时取用后删除)。 */
  const detailErrors = new Map<string, string>();
  function loadTaskDetail(id: string): Promise<boolean> {
    const existing = detailInflight.get(id);
    if (existing) {
      detailReloadPending.add(id);
      return existing;
    }
    let ok = false;
    const promise = (async () => {
      try {
        do {
          detailReloadPending.delete(id);
          try {
            const detail = await api.getTask(id);
            // 迟到守卫:响应到达时已切到别的任务/已清选择则丢弃。此前只比对「已展示详情」
            // 的 id(currentTask.value?.task.id),旧任务 A 的迟到响应到达时该条件恒真,
            // 会把 A 强制覆盖到已选中的 B 上。
            if (currentTaskId.value !== id) return true;
            // 用量单独记账：usage 事件高频且只改 token 累计，若计入详情签名会让每个 usage
            // 事件都替换 currentTask，打穿全部依赖它的 markdown 预渲染缓存（C-2A）。
            // 详情其余内容不变时保持引用；用量值有变化才更新 currentTaskUsage。
            const usage = detail.usage_total ?? null;
            const sig = contentSignature({ ...detail, usage_total: undefined });
            // id 检查兜底:切任务后旧签名残留时,即便内容碰巧相同也必须替换(现状是别的任务/null)
            if (sig !== detailSignature || currentTask.value?.task.id !== id) {
              detailSignature = sig;
              currentTask.value = detail;
            }
            const prevUsage = currentTaskUsage.value;
            if (
              !prevUsage ||
              !usage ||
              prevUsage.prompt_tokens !== usage.prompt_tokens ||
              prevUsage.completion_tokens !== usage.completion_tokens ||
              prevUsage.reasoning_tokens !== usage.reasoning_tokens
            ) {
              currentTaskUsage.value = usage;
            }
            ok = true;
            detailErrors.delete(id);
          } catch (e) {
            console.error('加载任务详情失败', e);
            detailErrors.set(id, e instanceof Error ? e.message : String(e));
            break;
          }
        } while (detailReloadPending.delete(id));
      } finally {
        detailInflight.delete(id);
        // 收尾窗口内又收到刷新意图(while 判定之后、finally 之前):补发一次,
        // 避免事件驱动的最后一次刷新被丢掉。
        if (detailReloadPending.delete(id)) void loadTaskDetail(id);
      }
      return ok;
    })();
    detailInflight.set(id, promise);
    return promise;
  }

  /** 调用追踪记录刷新:失败静默(保持旧值),「调用情况」tab 激活时由 llm_call 事件驱动;
   *  同款内容签名去重(multi/team 并行调用落库事件密集,记录未变时保持引用,面板零重渲染) */
  let callsSignature = '';
  async function loadTaskCalls(taskId: string): Promise<void> {
    try {
      const calls = await api.getTaskCalls(taskId);
      // 迟到守卫:响应到达时已切任务则丢弃(签名是全局限定,不能替代归属校验)
      if (currentTaskId.value !== taskId) return;
      const sig = contentSignature(calls);
      if (sig !== callsSignature) {
        callsSignature = sig;
        taskCalls.value = calls;
      }
    } catch {
      // 静默:调用追踪是辅助面板,失败不影响主流程
    }
  }

  /**
   * 文件变更清单刷新:同款内容签名去重(签名含顶层 undected 与原因,故缺项态变化也会触发替换)。
   * **失败静默保留旧值**——把「请求失败」清成「没有改动」是最坏的一种谎报。
   */
  let changesSignature = '';
  async function loadTaskChanges(taskId: string): Promise<void> {
    try {
      const data = await api.getTaskChanges(taskId);
      // 迟到守卫:同 loadTaskCalls(报告未列的同族第五处)
      if (currentTaskId.value !== taskId) return;
      const sig = contentSignature(data);
      if (sig !== changesSignature) {
        changesSignature = sig;
        taskFileChanges.value = data.changes;
        taskChangesUndected.value = data.undectedReason;
      }
    } catch {
      // 静默:文件变更是辅助信息,失败不影响主流程
    }
  }

  /** 清空当前任务的文件变更态(清单 + 缺项原因 + 签名;切任务/删除/清选择三处共用) */
  function clearTaskChanges(): void {
    taskFileChanges.value = [];
    taskChangesUndected.value = null;
    changesSignature = contentSignature([]);
  }

  /** 统一的「清空当前任务」出口:删除事件、删除动作、手动清选择三处共用。
   *  `persist=false` 仅供确实不需要动持久化选择的内部场景;默认三处都清持久化。 */
  function resetCurrentTaskState(options: { persist?: boolean; clearAgentStatus?: boolean } = {}): void {
    const { persist = true, clearAgentStatus = true } = options;
    currentTaskId.value = null;
    currentTask.value = null;
    currentTaskUsage.value = null;
    detailSignature = '';
    taskCalls.value = [];
    callsSignature = contentSignature([]);
    clearTaskChanges();
    clearAllLiveDeltas();
    // 执行轨迹同理:轨迹是**当前任务**的展示数据,切任务/删除后必须清空——
    // 留着旧任务的轨迹会让新任务的时间线显示别人的思考。
    clearTaskTrace();
    clearTaskToolAuth(); // 瞬态队列属于当前任务,切走/删除后不得残留
    if (clearAgentStatus) lastAgentStatus.value = null;
    taskLoadError.value = null;
    if (persist) persistCurrentTaskId(null);
  }

  /** 关闭任务详情加载错误条(下一次成功选择也会自动清空)。 */
  function dismissTaskLoadError(): void {
    taskLoadError.value = null;
  }

  async function selectTask(id: string): Promise<void> {
    const previousId = currentTaskId.value;
    const previousTask = currentTask.value;
    const previousUsage = currentTaskUsage.value;
    const previousSignature = detailSignature;
    const previousAgentStatus = lastAgentStatus.value;
    taskLoadError.value = null;
    if (previousId !== id) uiPrefsBridge().resetAgentPanelAutoSuppress();
    currentTaskId.value = id;
    persistCurrentTaskId(id);
    // 先清详情再加载:加载失败时绝不能把旧任务详情挂在新 id 下(否则批准/删除会发往新 id,
    // 页面却显示旧任务)。失败分支恢复到切换前的 id/详情。
    currentTask.value = null;
    currentTaskUsage.value = null;
    detailSignature = '';
    // 切换任务时清空旧任务的调用记录(「调用情况」tab 由 watch/事件重新加载)
    // 与流式缓冲(批次 R4:旧任务的 delta 不带入新任务);
    // 同步重置内容签名,防止新任务首屏记录与旧任务签名碰巧相同而被去重跳过
    taskCalls.value = [];
    callsSignature = contentSignature([]);
    clearTaskChanges();
    clearAllLiveDeltas();
    clearTaskTrace();
    clearTaskToolAuth(); // 待确认队列随切换清空;成功后从快照端点重建
    // 最近 agent 状态同理:agent_status 不落库,新任务从空开始(等下一个事件)
    lastAgentStatus.value = null;
    const ok = await loadTaskDetail(id);
    if (!ok) {
      const reason = detailErrors.get(id) ?? '未知错误';
      detailErrors.delete(id);
      if (currentTaskId.value === id) {
        taskLoadError.value = `加载任务详情失败:${reason}`;
        currentTaskId.value = previousId;
        currentTask.value = previousTask;
        currentTaskUsage.value = previousUsage;
        detailSignature = previousSignature;
        lastAgentStatus.value = previousAgentStatus;
        persistCurrentTaskId(previousId);
        // 辅助面板随切换已清空;回到旧任务时补拉,避免用户看到空白调用记录/变更清单。
        if (previousId) {
          void loadTaskCalls(previousId);
          void loadTaskChanges(previousId);
          void loadTaskTrace(previousId);
          void loadTaskToolAuthSnapshot(previousId);
        }
        return;
      }
    }
    // 迟到守卫(F-P0-9):快速切换任务 A→B 时，若 A 响应迟到，loadTaskDetail 会提前 return true；
    // 此处必须复核归属，避免把 B 的轨迹与待确认队列覆盖成旧任务 A。
    if (!ok || currentTaskId.value !== id) return;
    void loadTaskChanges(id);
    void loadTaskTrace(id);
    void loadTaskToolAuthSnapshot(id);
  }

  /** 清空当前任务选择(任务被删除/列表已无该 id 时;同步清持久化) */
  function clearSelectedTask(): void {
    resetCurrentTaskState();
  }

  /**
   * 恢复上次选中的任务(实跑问题 4):重启后 currentTaskId 若仍是内存态,
   * Agent 面板与调用记录将无入口加载,用户感知为「记录丢失」。
   * 在任务列表加载完成后调用:仅当持久化的 id 仍在列表中才恢复,
   * 否则清空(任务已被删除时不留下悬空选择)。
   */
  async function restoreSelectedTask(): Promise<void> {
    if (currentTaskId.value) return; // 已有选择(会话内切换路径)不覆盖
    const saved = readStoredCurrentTaskId();
    if (!saved) return;
    if (!tasks.value.some((t) => t.id === saved)) {
      persistCurrentTaskId(null);
      return;
    }
    await selectTask(saved);
    await loadTaskCalls(saved);
  }

  /** 切换顶层模式(同模式幂等;程序性隐藏抽屉不置抑制标记,切模式清空残留错误) */
  function setAppMode(mode: 'roleplay' | 'task'): void {
    if (appMode.value === mode) return;
    appMode.value = mode;
    taskLoadError.value = null;
    uiPrefsBridge().hideAgentPanel();
    if (mode === 'task') {
      void loadTasks().then(() => restoreSelectedTask());
      void loadGlobalTaskUsage();
      startTaskEvents();
    } else {
      stopTaskEvents();
    }
    reloadSettings();
    persistAppMode();
  }

  /**
   * 设置「启动默认模式」(首启引导第一问与「综合设置 → 界面」共用)。
   * 写偏好的同时**立即切换**当前模式:用户改这个设置项的意图就是「现在用它」,
   * 只写偏好会让界面在下次启动前毫无变化(且与首启引导「选完即进入」的手感一致)。
   */
  function setDefaultAppMode(mode: AppMode): void {
    defaultAppMode.value = mode;
    writeDefaultAppMode(localStorage, mode);
    if (appMode.value !== mode) setAppMode(mode);
  }

  // ===== 任务事件 SSE 订阅(WP5)与兜底轮询(拆入 stores/taskEvents.ts) =====
  const {
    lastSeqByTask,
    pullAfter,
    startTaskEvents,
    stopTaskEvents,
    startTaskPolling,
    stopTaskPolling,
  } = createTaskEventsController({
    appMode,
    currentTaskId,
    taskEventsState,
    loadTasks,
    loadTaskDetail,
    loadGlobalTaskUsage,
    loadTaskCalls,
    loadTaskChanges,
    appendLiveDelta,
    clearLiveDelta,
    setAgentStatus,
    resetCurrentTaskState,
  });

  // ===== CRUD(本地乐观更新保留;状态变化由 SSE 事件驱动后续刷新,不再合成伪事件) =====

  /** 新建任务(执行者库/六模式/custom 绑定与对比名单/逐任务连接/工作区冻结;非 custom 门控不下发流程键) */
  async function createTask(
    title: string,
    executorId?: string,
    workspace?: string,
  ): Promise<api.TaskRecord> {
    const isCustom = taskRunMode.value === 'custom';
    // 空名单不下发:后端把「给了空数组」判 400(空名单 = 名存实亡),
    // 「要跑强制模式」的正确写法是不带这个键。UI 同时给出即时警示。
    const compareIds =
      isCustom && taskFlowMode.value === 'compare' && taskFlowIds.value.length > 0
        ? taskFlowIds.value
        : undefined;
    const task = await api.createTask(
      title,
      executorId,
      taskRunMode.value,
      undefined,
      isCustom ? taskFlowId.value || undefined : undefined,
      compareIds,
      // 连接不做模式门控:六模式都会用到 provider,空串 = 跟随默认连接(不下发该键)
      taskConnectionId.value || undefined,
      workspace,
      taskAuthorizationTier.value,
    );
    tasks.value = [task, ...tasks.value];
    listSignature = contentSignature(tasks.value); // 本地乐观改写后同步签名(下次事件刷新同内容时不再替换)
    await selectTask(task.id);
    return task;
  }

  async function runTask(id: string): Promise<void> {
    await api.runTask(id);
    // 任务开始执行时自动展开一次 Agent 面板(进度可见性);用户若已主动收起则不打扰
    uiPrefsBridge().autoOpenAgentPanel();
    await loadTaskDetail(id);
  }

  async function stopTask(id: string): Promise<void> {
    await api.stopTask(id);
    await loadTaskDetail(id);
  }

  /** 改绑自定义流程(B 批 B3;全量替换 flowId/flowIds,本地就地更新并清过期 flow_snapshot) */
  async function bindTask(id: string, flowId: string | null, flowIds: string[]): Promise<void> {
    const task = await api.bindTask(id, flowId, flowIds);
    tasks.value = tasks.value.map((t) => (t.id === id ? task : t));
    listSignature = contentSignature(tasks.value); // 同步签名(下次事件刷新同内容时不再替换)
    if (currentTask.value?.task.id === id) {
      currentTask.value = { ...currentTask.value, task, flow_snapshot: null };
    }
  }

  /** 批准计划(plan 模式):plan 可选(修改后批准),execMode 可选(本次执行方式,
   *  缺省 approved_plan = 按计划逐步执行);成功后刷新该任务详情 */
  async function approveTask(
    id: string,
    plan?: api.TaskStep[],
    execMode?: api.TaskApproveExecMode,
  ): Promise<void> {
    await api.approveTask(id, plan, execMode);
    // 批准后任务进入执行:同样自动展开一次
    uiPrefsBridge().autoOpenAgentPanel();
    await loadTaskDetail(id);
  }

  /** 终态追加指令(批次 R2a;R2b+ 扩 mode):仅终态可调用(后端门禁 409);
   *  mode=append(缺省)追加进 result,mode=replace 整体替换(段标「修订 N」);
   *  成功后刷新详情(messages 指令历史 + result 随详情带出) */
  async function followupTask(
    id: string,
    content: string,
    mode: 'append' | 'replace' = 'append',
  ): Promise<void> {
    await api.followupTask(id, content, mode);
    await loadTaskDetail(id);
  }

  /** 批准环节规划对话(批次 R2b):仅 planned 态;同步等待修订完成,
   *  成功后刷新详情(修订计划 + plan_chat 对话记录随详情带出) */
  async function planChatTask(id: string, message: string): Promise<void> {
    await api.planChatTask(id, message);
    await loadTaskDetail(id);
  }

  async function deleteTask(id: string): Promise<void> {
    await api.deleteTask(id);
    tasks.value = tasks.value.filter((t) => t.id !== id);
    listSignature = contentSignature(tasks.value); // 同步签名(同上)
    forgetTaskCaches(id, { last: lastSeqByTask, pullAfter });
    if (currentTaskId.value === id) {
      // 删除当前任务:清选择/详情/辅助面板/持久化/lastAgentStatus,统一走单一出口。
      resetCurrentTaskState();
    }
  }

  return {
    appMode,
    defaultAppMode,
    taskRunMode,
    taskFlowId,
    taskFlowMode,
    taskFlowIds,
    taskConnectionId,
    taskAuthorizationTier,
    tasks,
    currentTaskId,
    currentTask,
    currentTaskUsage,
    globalTaskUsage,
    taskCalls,
    taskFileChanges,
    taskChangesUndected,
    liveBuffers,
    lastAgentStatus,
    taskLoadError,
    taskListError,
    taskEventsState,
    // 执行轨迹(TMSHOW-2/3):override = 本任务档位覆盖(null 跟随设置页默认档)
    taskTrace: traceState.rows,
    taskTraceTruncated: traceState.truncated,
    taskTraceLoading: traceState.loading,
    taskTraceError: traceState.error,
    taskTranscriptOverride: traceState.modeOverride,
    loadTaskTrace,
    setTaskTranscriptMode: (next: Parameters<typeof setTaskTranscriptMode>[1]) => setTaskTranscriptMode(currentTaskId.value, next),
    setTaskRunMode,
    setTaskFlowId,
    setTaskFlowMode,
    setTaskFlowIds,
    setTaskConnectionId,
    setTaskAuthorizationTier,
    setAppMode,
    setDefaultAppMode,
    loadTasks,
    loadGlobalTaskUsage,
    loadTaskCalls,
    loadTaskChanges,
    createTask,
    selectTask,
    clearSelectedTask,
    dismissTaskLoadError,
    restoreSelectedTask,
    loadTaskDetail,
    runTask,
    stopTask,
    bindTask,
    approveTask,
    followupTask,
    planChatTask,
    deleteTask,
    startTaskEvents,
    stopTaskEvents,
    startTaskPolling,
    stopTaskPolling,
  };
});
