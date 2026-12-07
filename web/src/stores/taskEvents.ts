// 任务事件 SSE 订阅、指数退避重连、PRODCAP-1 seq 断点补拉与 5s 兜底轮询（自 stores/task.ts 拆分）。
import type { Ref } from 'vue';
import * as api from '../api';
import { forgetTaskCaches, reportChatEvent, uiPrefsBridge } from './storeBridge';
import { appendTrace as appendTaskTrace, resumeTaskTrace } from '../composables/useTaskTrace';
import {
  applyTaskToolAuthRequired,
  applyTaskToolAuthResolved,
  clearPendingTaskToolAuth,
  loadTaskToolAuthSnapshot,
} from '../composables/useTaskToolAuth';

/** SSE 断线重连:退避起步 1s,指数翻倍,封顶 15s */
export const RECONNECT_BASE_MS = 1000;
export const RECONNECT_MAX_MS = 15000;
/** 连接建立成功的判定窗口:存活超过该窗口即视为已恢复 */
export const CONNECT_SETTLE_MS = 1500;
/** 兜底轮询间隔:SSE 断开期间的低频保活 */
export const FALLBACK_POLL_MS = 5000;
/** 终态任务状态:事件到达时刷新全局 token 累计 */
export const TERMINAL_STATUSES = new Set(['done', 'partial', 'error', 'ended']);

export interface TaskEventsDeps {
  appMode: Ref<'roleplay' | 'task'>;
  currentTaskId: Ref<string | null>;
  taskEventsState: Ref<'idle' | 'connecting' | 'connected' | 'reconnecting'>;
  loadTasks: () => Promise<void>;
  loadTaskDetail: (id: string) => Promise<boolean>;
  loadGlobalTaskUsage: () => Promise<void>;
  loadTaskCalls: (taskId: string) => Promise<void>;
  loadTaskChanges: (taskId: string) => Promise<void>;
  appendLiveDelta: (ev: api.TaskEvent) => void;
  clearLiveDelta: (phase: string, stepIndex?: number) => void;
  setAgentStatus: (ev: api.TaskEvent) => void;
  resetCurrentTaskState: (options?: { persist?: boolean; clearAgentStatus?: boolean }) => void;
}

export function createTaskEventsController(deps: TaskEventsDeps) {
  let closeTaskEvents: (() => void) | null = null;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let reconnectDelay = RECONNECT_BASE_MS;
  let settleTimer: ReturnType<typeof setTimeout> | null = null;
  let taskPollTimer: ReturnType<typeof setInterval> | null = null;

  const lastSeqByTask = new Map<string, number>();
  const pullAfter = new Map<string, number>();
  const pullRunning = new Set<string>();

  function trackEventSeq(ev: api.TaskEvent): void {
    if (typeof ev.seq !== 'number') return;
    const prev = lastSeqByTask.get(ev.task_id);
    if (prev !== undefined && ev.seq > prev + 1) {
      console.warn(
        `[kedai] 任务事件缺口(任务 ${ev.task_id}:已见 seq=${prev},收到 seq=${ev.seq}),开始补拉`,
      );
      void pullTaskEvents(ev.task_id, prev);
    }
    if (prev === undefined || ev.seq > prev) lastSeqByTask.set(ev.task_id, ev.seq);
  }

  async function pullTaskEvents(taskId: string, after: number): Promise<void> {
    const queued = pullAfter.get(taskId);
    pullAfter.set(taskId, queued === undefined ? after : Math.min(queued, after));
    if (pullRunning.has(taskId)) return;
    pullRunning.add(taskId);
    try {
      let start: number | undefined;
      while ((start = pullAfter.get(taskId)) !== undefined) {
        pullAfter.delete(taskId);
        let events: api.TaskEvent[];
        try {
          const pull = await api.getTaskEvents(taskId, start);
          if (pull.truncated) {
            console.warn(
              `[kedai] 任务事件保留窗口已截断(任务 ${taskId},起点 seq=${start}),更早的进度事件不可补回`,
            );
          }
          events = pull.events;
        } catch (e) {
          console.warn('[kedai] 任务事件补拉失败(等待下一次缺口或重连补偿)', e);
          break;
        }
        for (const ev of events) {
          const last = lastSeqByTask.get(taskId);
          if (typeof ev.seq === 'number' && (last === undefined || ev.seq > last)) {
            lastSeqByTask.set(taskId, ev.seq);
          }
          dispatchTaskEvent(ev);
        }
      }
    } finally {
      pullRunning.delete(taskId);
    }
  }

  function onTaskEvent(ev: api.TaskEvent): void {
    reportChatEvent(ev);
    trackEventSeq(ev);
    dispatchTaskEvent(ev);
  }

  function dispatchTaskEvent(ev: api.TaskEvent): void {
    switch (ev.kind) {
      case 'created':
        void deps.loadTasks();
        break;
      case 'status':
      case 'plan':
      case 'subtask':
      case 'flow_bound':
        void deps.loadTasks();
        if (ev.task_id === deps.currentTaskId.value) void deps.loadTaskDetail(ev.task_id);
        if (ev.kind === 'status' && ev.status && TERMINAL_STATUSES.has(ev.status)) {
          void deps.loadGlobalTaskUsage();
          if (ev.task_id === deps.currentTaskId.value) {
            void deps.loadTaskChanges(ev.task_id);
            clearPendingTaskToolAuth();
          }
        }
        break;
      case 'usage':
        if (ev.task_id === deps.currentTaskId.value) void deps.loadTaskDetail(ev.task_id);
        void deps.loadGlobalTaskUsage();
        break;
      case 'llm_call':
        if (ev.task_id === deps.currentTaskId.value && uiPrefsBridge().isCallTraceOpen()) {
          void deps.loadTaskCalls(ev.task_id);
        }
        if (ev.task_id === deps.currentTaskId.value && ev.phase) {
          deps.clearLiveDelta(ev.phase, ev.step_index);
        }
        break;
      case 'delta':
        deps.appendLiveDelta(ev);
        break;
      case 'delta_reset':
        if (ev.task_id === deps.currentTaskId.value && ev.phase) {
          deps.clearLiveDelta(ev.phase, ev.step_index);
        }
        break;
      case 'approval_required':
        void deps.loadTasks();
        if (ev.task_id === deps.currentTaskId.value) void deps.loadTaskDetail(ev.task_id);
        break;
      case 'agent_status':
        deps.setAgentStatus(ev);
        if (ev.task_id === deps.currentTaskId.value) void deps.loadTaskDetail(ev.task_id);
        break;
      case 'deleted':
        void deps.loadTasks();
        forgetTaskCaches(ev.task_id, { last: lastSeqByTask, pullAfter });
        if (deps.currentTaskId.value === ev.task_id) {
          deps.resetCurrentTaskState();
        }
        break;
      case 'file_changed':
        if (ev.task_id === deps.currentTaskId.value) void deps.loadTaskChanges(ev.task_id);
        break;
      case 'trace':
        appendTaskTrace(ev.task_id, ev.trace);
        break;
      case 'tool_authorization_required':
        applyTaskToolAuthRequired(ev);
        break;
      case 'tool_authorization_resolved':
        applyTaskToolAuthResolved(ev);
        break;
      case undefined:
        break;
      default: {
        // 穷尽性断言:后端 TaskEventKind 新增分类而此处漏接线时编译失败
        const unhandled: never = ev.kind;
        void unhandled;
        break;
      }
    }
  }

  function connectTaskEvents(): void {
    deps.taskEventsState.value = reconnectDelay > RECONNECT_BASE_MS ? 'reconnecting' : 'connecting';
    closeTaskEvents = api.streamTaskEvents(onTaskEvent, onTaskEventsClosed);
    settleTimer = setTimeout(() => {
      settleTimer = null;
      if (reconnectDelay > RECONNECT_BASE_MS) {
        console.info('[kedai] 任务事件流已恢复(settle 窗口内未再断开),退避复位');
      }
      reconnectDelay = RECONNECT_BASE_MS;
      deps.taskEventsState.value = 'connected';
      stopTaskPolling();
      void deps.loadTasks();
      if (deps.currentTaskId.value) void deps.loadTaskDetail(deps.currentTaskId.value);
      void deps.loadGlobalTaskUsage();
      const resumeTask = deps.currentTaskId.value;
      const resumeAfter = resumeTask ? lastSeqByTask.get(resumeTask) : undefined;
      if (resumeTask && resumeAfter !== undefined) void pullTaskEvents(resumeTask, resumeAfter);
      if (resumeTask) resumeTaskTrace(resumeTask);
      if (resumeTask) void loadTaskToolAuthSnapshot(resumeTask);
    }, CONNECT_SETTLE_MS);
  }

  function onTaskEventsClosed(err?: Error): void {
    closeTaskEvents = null;
    if (settleTimer) {
      clearTimeout(settleTimer);
      settleTimer = null;
    }
    if (deps.appMode.value !== 'task') {
      deps.taskEventsState.value = 'idle';
      return;
    }
    deps.taskEventsState.value = 'reconnecting';
    console.warn(`[kedai] 任务事件流断开,${reconnectDelay}ms 后重连(期间 5s 兜底轮询保活)`, err);
    startTaskPolling();
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      connectTaskEvents();
    }, reconnectDelay);
    reconnectDelay = Math.min(reconnectDelay * 2, RECONNECT_MAX_MS);
  }

  function startTaskEvents(): void {
    if (closeTaskEvents || reconnectTimer) return;
    reconnectDelay = RECONNECT_BASE_MS;
    connectTaskEvents();
  }

  function stopTaskEvents(): void {
    deps.taskEventsState.value = 'idle';
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    if (settleTimer) {
      clearTimeout(settleTimer);
      settleTimer = null;
    }
    stopTaskPolling();
    if (closeTaskEvents) {
      console.debug('[kedai] 任务事件流订阅已关闭(退出任务模式)');
      closeTaskEvents();
      closeTaskEvents = null;
    }
  }

  function startTaskPolling(): void {
    if (taskPollTimer) return;
    console.debug('[kedai] 任务兜底轮询启动(SSE 断开期间 5s 保活)');
    taskPollTimer = setInterval(() => {
      void deps.loadTasks();
      const id = deps.currentTaskId.value;
      if (id) {
        void deps.loadTaskDetail(id);
        resumeTaskTrace(id);
        void loadTaskToolAuthSnapshot(id);
      }
    }, FALLBACK_POLL_MS);
  }

  function stopTaskPolling(): void {
    if (taskPollTimer) {
      console.debug('[kedai] 任务兜底轮询停止(事件流已恢复)');
      clearInterval(taskPollTimer);
      taskPollTimer = null;
    }
  }

  return {
    lastSeqByTask,
    pullAfter,
    startTaskEvents,
    stopTaskEvents,
    startTaskPolling,
    stopTaskPolling,
  };
}
