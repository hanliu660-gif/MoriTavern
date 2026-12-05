// 全局默认副 API（辅助轻快模型）API 客户端：记忆表 / 会话压缩 / 小手机 / 生图提词统一继承。
import { request } from './client';

export interface AuxApiConfig {
  connection_id: string;
  model_override: string;
}

export async function getAuxApiConfig(): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api');
  return res.config ?? { connection_id: '', model_override: '' };
}

export async function saveAuxApiConfig(config: AuxApiConfig): Promise<AuxApiConfig> {
  const res = await request<{ ok: boolean; config: AuxApiConfig }>('/settings/aux-api', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  return res.config;
}
