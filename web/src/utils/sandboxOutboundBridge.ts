// sandboxOutboundBridge.ts — L1 零密钥出站发包钩子桥注册表（解耦 L2 chat store 与 L3 cardScriptHost）。
// 仅承载内存回调，不含任何 DOM/框架/API 凭据依赖。

export interface OutboundHookInputPayload {
  session_id?: string;
  gen_type?: string;
  model: string;
  chat_completion_source: string;
  preset_name: string;
  messages: Array<{ role: string; content: unknown }>;
  temperature: number;
  top_p: number;
  max_tokens: number;
  stream: boolean;
  reasoning_effort?: string | null;
}

export interface OutboundHookRunResult {
  ok: boolean;
  modified: boolean;
  promptHooked: boolean;
  fetchHooked: boolean;
  payload?: Record<string, unknown>;
  error?: string;
}

export type OutboundHookRunner = (
  payload: OutboundHookInputPayload,
  timeoutMs?: number,
) => Promise<OutboundHookRunResult | null>;

export type SandboxLocalStorageSyncSink = (op: string, key?: string, value?: string) => void;
export type SandboxReloadSink = () => void;

let activeRunner: OutboundHookRunner | null = null;
let activeStorageSink: SandboxLocalStorageSyncSink | null = null;
let activeReloadSink: SandboxReloadSink | null = null;

export function registerOutboundHookRunner(runner: OutboundHookRunner): void {
  activeRunner = runner;
}

export function unregisterOutboundHookRunner(runner?: OutboundHookRunner): void {
  if (!runner || activeRunner === runner) activeRunner = null;
}

export function hasOutboundHookRunner(): boolean {
  return activeRunner !== null;
}

export async function runRegisteredOutboundHooks(
  payload: OutboundHookInputPayload,
  timeoutMs = 2500,
): Promise<OutboundHookRunResult | null> {
  if (!activeRunner) return null;
  try {
    return await activeRunner(payload, timeoutMs);
  } catch {
    return null;
  }
}

export function registerSandboxStorageSyncSink(sink: SandboxLocalStorageSyncSink): void {
  activeStorageSink = sink;
}

export function unregisterSandboxStorageSyncSink(sink?: SandboxLocalStorageSyncSink): void {
  if (!sink || activeStorageSink === sink) activeStorageSink = null;
}

export function syncSandboxLocalStorage(op: string, key?: string, value?: string): void {
  try {
    activeStorageSink?.(op, key, value);
  } catch {
    /* 忽略同步失败 */
  }
}

export function registerSandboxReloadSink(sink: SandboxReloadSink): void {
  activeReloadSink = sink;
}

export function unregisterSandboxReloadSink(sink?: SandboxReloadSink): void {
  if (!sink || activeReloadSink === sink) activeReloadSink = null;
}

/** 面板改写 localStorage 后触发后台 /sandbox.html 重载，让只在 init() 读配置的插件立即生效。 */
export function requestSandboxReload(): void {
  try {
    activeReloadSink?.();
  } catch {
    /* 忽略重载异常 */
  }
}

const DISABLED_REASONING_EFFORTS = new Set(['none', '0', 'off', 'min', 'minimal', 'false', 'auto']);

/**
 * 从出站钩子改写后的载荷中解析最终要下发给上游的 `reasoning_effort`：
 * - 插件在面板里切换思考等级（low/medium/high/xhigh）或禁止思考时，忠实跟随插件改写结果；
 * - 若插件同时写了 `custom_include_body`（如双马尾在 forbid 模式下用 `reasoning_effort:'min'`
 *   占位并把目标值写进 `custom_include_body`），优先采用 `custom_include_body` 中的值；
 * - 若插件设为 `auto`（透传），入站时已把森屿底栏档位带入 `working.reasoning_effort`，因此此处自然保留底栏档位；
 * - 返回 `null` 表示显式清空（禁止思考或插件主动删除字段）；返回 `undefined` 表示未介入，维持原值。
 */
export function resolveOutboundHookReasoningEffort(
  payload: Record<string, unknown>,
  fetchHooked: boolean,
): string | null | undefined {
  let explicitBodyEffort: string | null = null;
  if (typeof payload.custom_include_body === 'string' && payload.custom_include_body.includes('reasoning_effort')) {
    const m = /reasoning_effort["']?\s*[:=]\s*["']?([a-zA-Z0-9_-]+)/.exec(payload.custom_include_body);
    if (m?.[1]) explicitBodyEffort = m[1].trim();
  }
  const topLevelEffort =
    typeof payload.reasoning_effort === 'string' && payload.reasoning_effort.trim()
      ? payload.reasoning_effort.trim()
      : null;

  const chosen = explicitBodyEffort ?? topLevelEffort;
  if (chosen) {
    const lower = chosen.toLowerCase();
    if (DISABLED_REASONING_EFFORTS.has(lower)) {
      return fetchHooked ? null : undefined;
    }
    return lower === 'xhigh' ? 'high' : lower;
  }
  return fetchHooked ? null : undefined;
}
