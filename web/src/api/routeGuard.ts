// 路由体检与保缓存反指纹微扰前端 API 客户端 + 轻量响应式展示模式缓存。
import { ref } from 'vue';
import { authorizedFetch, BASE } from './client';

export type RouteHealthLevel = 'v1_verified' | 'v2_echo' | 'v3_suspect' | 'v4_mismatch';
export type RouteBadgeMode = 'anomaly_only' | 'always' | 'off';
export type RoutePerturbMode = 'off' | 'tail_imprint' | 'soft_space';
export type RouteSessionSaltMode = 'off' | 'fixed' | 'random';
export type RouteEffortGuideMode = 'off' | 'low' | 'medium' | 'high';
export type RouteContextArmorMode = 'off' | 'compact';

export interface RouteHealthReport {
  level: RouteHealthLevel | string;
  requested_model: string;
  response_model?: string;
  response_id?: string;
  system_fingerprint?: string;
  has_thought_signature: boolean;
  ttft_ms: number;
  total_ms: number;
  token_chunks: number;
  content_chars: number;
  reasoning_chars: number;
  reasoning_tokens: number;
  completion_tokens: number;
  tokens_per_sec?: number;
  chars_per_sec?: number;
  non_stream_dump: boolean;
  finish_reason?: string;
  reasons: string[];
}

export interface RouteGuardConfig {
  diagnostics_enabled: boolean;
  show_badge_mode: RouteBadgeMode;
  perturb_mode: RoutePerturbMode;
  isolate_side_requests: boolean;
  session_salt_mode: RouteSessionSaltMode;
  system_demote: boolean;
  wire_json_escape: boolean;
  stream_tool_carrier: boolean;
  native_effort_guide: RouteEffortGuideMode;
  context_armor: RouteContextArmorMode;
}

export const DEFAULT_ROUTE_GUARD_CONFIG: RouteGuardConfig = {
  diagnostics_enabled: true,
  show_badge_mode: 'anomaly_only',
  perturb_mode: 'off',
  isolate_side_requests: true,
  session_salt_mode: 'off',
  system_demote: false,
  wire_json_escape: false,
  stream_tool_carrier: false,
  native_effort_guide: 'off',
  context_armor: 'off',
};

/** 全局共享的当前徽章展示策略（修改设置保存后气泡立即可见变化，无需刷新页面） */
export const routeBadgeMode = ref<RouteBadgeMode>('anomaly_only');
let loadedOnce = false;
let inflight: Promise<RouteGuardConfig> | null = null;

export function syncRouteBadgeMode(mode?: string): void {
  if (mode === 'always' || mode === 'off' || mode === 'anomaly_only') {
    routeBadgeMode.value = mode;
  }
}

export function extractRouteHealth(extra: Record<string, unknown> | undefined): RouteHealthReport | null {
  const raw = extra?.route_health;
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Partial<RouteHealthReport>;
  if (typeof obj.level !== 'string' || typeof obj.requested_model !== 'string') return null;
  return obj as RouteHealthReport;
}

export async function getRouteGuardConfig(): Promise<RouteGuardConfig> {
  const res = await authorizedFetch(`${BASE}/route-guard/config`, { method: 'GET' }, false);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const data = (await res.json()) as { config?: RouteGuardConfig };
  const cfg = { ...DEFAULT_ROUTE_GUARD_CONFIG, ...(data.config ?? {}) };
  syncRouteBadgeMode(cfg.show_badge_mode);
  loadedOnce = true;
  return cfg;
}

export async function ensureRouteGuardLoaded(): Promise<void> {
  if (loadedOnce) return;
  if (!inflight) {
    inflight = getRouteGuardConfig()
      .catch(() => DEFAULT_ROUTE_GUARD_CONFIG)
      .finally(() => {
        inflight = null;
      });
  }
  await inflight;
}

export async function updateRouteGuardConfig(config: RouteGuardConfig): Promise<RouteGuardConfig> {
  const res = await authorizedFetch(`${BASE}/route-guard/config`, {
    method: 'PUT',
    body: JSON.stringify({ config }),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const data = (await res.json()) as { config?: RouteGuardConfig };
  const saved = { ...DEFAULT_ROUTE_GUARD_CONFIG, ...(data.config ?? config) };
  syncRouteBadgeMode(saved.show_badge_mode);
  loadedOnce = true;
  return saved;
}
