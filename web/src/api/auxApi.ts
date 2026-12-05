// 全局默认副 API（辅助轻快模型）与连接备用镜像域名容灾 API 客户端。
import { request } from './client';

export interface AuxApiConfig {
  connection_id: string;
  model_override: string;
  apply_preset_framing?: boolean;
  /** "" = 跟随当前激活 ST 预设，"__none__" = 不套用，其余 = 预设库 ID */
  preset_id?: string;
}

export async function getAuxApiConfig(): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api');
  return res.config ?? { connection_id: '', model_override: '', apply_preset_framing: true, preset_id: '' };
}

export async function saveAuxApiConfig(config: AuxApiConfig): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  return res.config;
}

export type ConnectionFallbacksMap = Record<string, string[]>;

export async function getConnectionFallbacks(): Promise<ConnectionFallbacksMap> {
  const res = await request<{ ok: boolean; fallbacks: ConnectionFallbacksMap }>('/settings/connection-fallbacks');
  return res.fallbacks ?? {};
}

export async function saveConnectionFallbacks(
  fallbacks: ConnectionFallbacksMap,
): Promise<ConnectionFallbacksMap> {
  const res = await request<{ ok: boolean; fallbacks: ConnectionFallbacksMap }>('/settings/connection-fallbacks', {
    method: 'PUT',
    body: JSON.stringify({ fallbacks }),
  });
  return res.fallbacks ?? {};
}
