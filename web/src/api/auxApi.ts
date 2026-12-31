// 全局默认副 API（辅助轻快模型）与连接备用镜像域名容灾 API 客户端。
import { request } from './client';

export interface AuxApiConfig {
  connection_id: string;
  model_override: string;
  apply_preset_framing?: boolean;
  /** "" = 跟随当前激活 ST 预设，"__none__" = 不套用，其余 = 预设库 ID */
  preset_id?: string;
}

function checkedAux(res: { ok: boolean; config: AuxApiConfig }): AuxApiConfig {
  if (res?.ok !== true || typeof res.config?.connection_id !== 'string' ||
      typeof res.config.model_override !== 'string') {
    throw new Error('副 API 设置回执不完整，请重试。');
  }
  return res.config;
}

export async function getAuxApiConfig(): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api');
  return checkedAux(res);
}

export async function saveAuxApiConfig(config: AuxApiConfig): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  return checkedAux(res);
}

export type ConnectionFallbacksMap = Record<string, string[]>;

function checkedFallbacks(res: { ok: boolean; fallbacks: ConnectionFallbacksMap }): ConnectionFallbacksMap {
  if (res?.ok !== true || !res.fallbacks || typeof res.fallbacks !== 'object' ||
      Array.isArray(res.fallbacks) || Object.values(res.fallbacks).some(
        list => !Array.isArray(list) || list.some(value => typeof value !== 'string'),
      )) {
    throw new Error('备用地址回执不完整，请重试。');
  }
  return res.fallbacks;
}

export async function getConnectionFallbacks(): Promise<ConnectionFallbacksMap> {
  const res = await request<{ ok: boolean; fallbacks: ConnectionFallbacksMap }>('/settings/connection-fallbacks');
  return checkedFallbacks(res);
}

export async function saveConnectionFallbacks(
  fallbacks: ConnectionFallbacksMap,
): Promise<ConnectionFallbacksMap> {
  const res = await request<{ ok: boolean; fallbacks: ConnectionFallbacksMap }>('/settings/connection-fallbacks', {
    method: 'PUT',
    body: JSON.stringify({ fallbacks }),
  });
  return checkedFallbacks(res);
}
