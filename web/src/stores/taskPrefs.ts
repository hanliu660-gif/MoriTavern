// 任务工作台偏好与选择状态的 localStorage 持久化纯函数（自 stores/task.ts 拆分）。
import type * as api from '../api';
import type { TaskFlowMode } from '../api/labels';
import { readDefaultAppMode, resolveLaunchMode } from '../onboarding';

const APP_MODE_KEY = 'kedai.appMode';
const TASK_RUN_MODE_KEY = 'kedai.taskRunMode.v1';
const TASK_FLOW_ID_KEY = 'kedai.taskFlowId.v1';
const TASK_FLOW_MODE_KEY = 'kedai.taskFlowMode.v1';
const TASK_FLOW_IDS_KEY = 'kedai.taskFlowIds.v1';
const TASK_CONNECTION_ID_KEY = 'kedai.taskConnectionId.v1';
const CURRENT_TASK_KEY = 'kedai.currentTaskId.v1';

const TASK_RUN_MODES = new Set(['legacy', 'solo', 'multi', 'plan', 'team', 'custom']);
const TASK_FLOW_MODES = new Set<TaskFlowMode>(['force', 'compare']);

export function readStoredCurrentTaskId(): string | null {
  try {
    const v = localStorage.getItem(CURRENT_TASK_KEY);
    return v && v.trim() ? v : null;
  } catch {
    return null;
  }
}

export function persistCurrentTaskId(id: string | null): void {
  try {
    if (id) localStorage.setItem(CURRENT_TASK_KEY, id);
    else localStorage.removeItem(CURRENT_TASK_KEY);
  } catch {
    /* 忽略 */
  }
}

export function readStoredAppMode(): 'roleplay' | 'task' {
  let sticky: string | null = null;
  try {
    sticky = localStorage.getItem(APP_MODE_KEY);
  } catch {
    /* 存储不可用:按「未设粘性记忆」处理,与 readDefaultAppMode 的容错一致 */
  }
  return resolveLaunchMode(readDefaultAppMode(localStorage), sticky);
}

export function persistAppModeValue(mode: 'roleplay' | 'task'): void {
  try {
    localStorage.setItem(APP_MODE_KEY, mode);
  } catch {
    /* 忽略 */
  }
}

export function readStoredTaskRunMode(): api.TaskRunMode {
  try {
    const v = localStorage.getItem(TASK_RUN_MODE_KEY) ?? '';
    return (TASK_RUN_MODES.has(v) ? v : 'legacy') as api.TaskRunMode;
  } catch {
    return 'legacy';
  }
}

export function persistTaskRunModeValue(mode: api.TaskRunMode): void {
  try {
    localStorage.setItem(TASK_RUN_MODE_KEY, mode);
  } catch {
    /* 忽略 */
  }
}

export function readStoredTaskFlowId(): string {
  try {
    return (localStorage.getItem(TASK_FLOW_ID_KEY) ?? '').trim();
  } catch {
    return '';
  }
}

export function persistTaskFlowIdValue(id: string): void {
  try {
    if (id) localStorage.setItem(TASK_FLOW_ID_KEY, id);
    else localStorage.removeItem(TASK_FLOW_ID_KEY);
  } catch {
    /* 忽略 */
  }
}

export function readStoredTaskFlowMode(): TaskFlowMode {
  try {
    const v = localStorage.getItem(TASK_FLOW_MODE_KEY) ?? '';
    return (TASK_FLOW_MODES.has(v as TaskFlowMode) ? v : 'force') as TaskFlowMode;
  } catch {
    return 'force';
  }
}

export function persistTaskFlowModeValue(mode: TaskFlowMode): void {
  try {
    localStorage.setItem(TASK_FLOW_MODE_KEY, mode);
  } catch {
    /* 忽略 */
  }
}

export function readStoredTaskFlowIds(): string[] {
  try {
    const raw = localStorage.getItem(TASK_FLOW_IDS_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const out: string[] = [];
    for (const item of parsed) {
      if (typeof item !== 'string') continue;
      const id = item.trim();
      if (id && !out.includes(id)) out.push(id);
    }
    return out;
  } catch {
    return [];
  }
}

export function persistTaskFlowIdsValue(ids: string[]): void {
  try {
    if (ids.length > 0) localStorage.setItem(TASK_FLOW_IDS_KEY, JSON.stringify(ids));
    else localStorage.removeItem(TASK_FLOW_IDS_KEY);
  } catch {
    /* 忽略 */
  }
}

export function readStoredTaskConnectionId(): string {
  try {
    return (localStorage.getItem(TASK_CONNECTION_ID_KEY) ?? '').trim();
  } catch {
    return '';
  }
}

export function persistTaskConnectionIdValue(id: string): void {
  try {
    if (id) localStorage.setItem(TASK_CONNECTION_ID_KEY, id);
    else localStorage.removeItem(TASK_CONNECTION_ID_KEY);
  } catch {
    /* 忽略 */
  }
}
