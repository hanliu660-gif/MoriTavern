// 设置 / 连接 / 模型 / Token 与提示词注入 API
import { ApiError, request } from './client';
import { checkedRegexScripts } from './regexResponse';
import { takeHistoryCount, type CountedMessage } from './historyCount';
import {
  requireArrayField,
  requireNumberField,
  requireObject,
  requireObjectField,
  requireStringField,
} from './shape';
import type {
  ConnectorInfo,
  KedaiImportBundle,
  PromptInjectConfig,
  PromptPreview,
  RegexScript,
  RuntimeSettings,
  RuntimeSettingsPatch,
  UserPersonaConfig,
} from './types';

/** 逐连接探测参数(2026-10-03 API 设置补全):显式 `connection` 草稿字段级覆盖 >
 *  `connection_id` 命中已存连接(缺省字段与密钥取已存值)> 皆缺省 = 测当前生效连接器 */
export interface ConnectionProbeParams {
  connection_id?: string;
  connection?: {
    connector_type?: string;
    base_url?: string;
    /** 留空/缺省 = 用已存密钥(密钥仅服务端持有);非空 = 显式覆盖 */
    api_key?: string;
    api_style?: string;
    model?: string;
  };
}

export async function testConnect(
  probe?: ConnectionProbeParams,
): Promise<{
  ok: boolean;
  message: string;
  models: string[];
  fallback_used?: boolean;
  http_status?: number | null;
  endpoint_reachable?: boolean;
  authenticated?: boolean;
}> {
  return request('/settings/connect', { method: 'POST', body: JSON.stringify(probe ?? {}) });
}

/** POST /api/settings/embedding/test:测试向量化连接(嵌入固定文本,回传实际维度与耗时) */
export async function testEmbedding(): Promise<{
  ok: boolean;
  dim?: number;
  latency_ms?: number;
  message: string;
}> {
  return request('/settings/embedding/test', { method: 'POST', body: '{}' });
}

export async function settingsInfo(): Promise<ConnectorInfo> {
  const data = await request<unknown>('/settings/info');
  // 形状闸门:调用方解构 connector/model/models 回填设置页,空对象会让连接器名恒为空
  return requireObject<ConnectorInfo>(data, '连接器信息');
}

export async function getModel(): Promise<string> {
  const data = await request<unknown>('/settings/model');
  return requireStringField(data, 'model', '模型信息');
}

export async function switchModel(model: string): Promise<{ model: string; changed: boolean }> {
  return request('/settings/model', { method: 'PUT', body: JSON.stringify({ model }) });
}

export async function listModels(): Promise<string[]> {
  const data = await request<unknown>('/settings/models');
  return requireArrayField<string>(data, 'models', '模型列表');
}

function checkedSettings(value: unknown): RuntimeSettings {
  const s = requireObject<RuntimeSettings>(value, '设置');
  if (typeof s.model !== 'string' || !Array.isArray(s.connections) ||
      !s.connections.every(c => c && typeof c.id === 'string' && typeof c.name === 'string' &&
        typeof c.model === 'string' && typeof c.enabled === 'boolean' && typeof c.base_url === 'string') ||
      ![s.default_temperature, s.default_top_p, s.default_max_tokens, s.max_context_tokens].every(Number.isFinite)) {
    throw new Error('设置响应格式异常，保留当前配置。');
  }
  return s;
}

export async function getSettings(): Promise<RuntimeSettings> {
  return checkedSettings(await request('/settings'));
}

/** POST /api/settings/refresh-models:向已保存的 API 请求可用模型列表;带探测参数时按连接探测 */
export async function refreshModels(
  probe?: ConnectionProbeParams,
): Promise<{ models: string[]; message: string | null }> {
  const data = await request<unknown>('/settings/refresh-models', {
    method: 'POST',
    body: JSON.stringify(probe ?? {}),
  });
  // 形状闸门:models 直接决定下拉框内容,解出 undefined 会让模型列表永久为空
  const models = requireArrayField<string>(data, 'models', '模型列表');
  const message = (data as { message?: unknown }).message;
  return { models, message: typeof message === 'string' ? message : null };
}

export async function saveSettings(
  patch: RuntimeSettingsPatch,
): Promise<{ ok: boolean; settings: RuntimeSettings }> {
  const result = await request<{ ok: boolean; settings: unknown }>('/settings', {
    method: 'PUT', body: JSON.stringify(patch),
  });
  if (result?.ok !== true) throw new Error('服务未确认设置已保存，请重试。');
  return { ok: true, settings: checkedSettings(result.settings) };
}

/** 按顺序预览当前角色与会话使用的提示词层。 */
export async function getPromptPreview(sessionId?: string, characterId?: string): Promise<PromptPreview> {
  const query = new URLSearchParams();
  if (sessionId) query.set('session_id', sessionId);
  if (characterId) query.set('character_id', characterId);
  return request(`/settings/prompt-preview${query.size ? `?${query}` : ''}`);
}

/** 仅读取当前生效的酒馆预设。 */
export async function getPromptInject(characterId?: string | null): Promise<PromptInjectConfig> {
  const data = await request<unknown>(characterId ? `/prompt-inject?character_id=${encodeURIComponent(characterId)}` : '/prompt-inject');
  return requireObjectField<PromptInjectConfig>(data, 'config', '预设配置');
}

// ===== 用户设定(USERPERSONA-1;角色扮演专属) =====

/** GET /api/user-persona:读取用户设定(enabled=false 也返回已存文本) */
export async function getUserPersona(): Promise<UserPersonaConfig> {
  const data = await request<unknown>('/user-persona');
  return requireObjectField<UserPersonaConfig>(data, 'config', '用户设定');
}

/** PUT /api/user-persona:保存用户设定(超长由后端 400,文案含字段名) */
export async function saveUserPersona(config: UserPersonaConfig): Promise<UserPersonaConfig> {
  const data = await request<unknown>('/user-persona', {
    method: 'PUT',
    body: JSON.stringify({ config }),
  });
  return requireObjectField<UserPersonaConfig>(data, 'config', '用户设定');
}

/** PUT /api/user-persona/binding:按角色快捷绑定或解绑面具(personaId=null 恢复跟随全局默认) */
export async function setUserPersonaBinding(
  characterId: string,
  personaId: string | null,
): Promise<UserPersonaConfig> {
  const data = await request<unknown>('/user-persona/binding', {
    method: 'PUT',
    body: JSON.stringify({ character_id: characterId, persona_id: personaId }),
  });
  return requireObjectField<UserPersonaConfig>(data, 'config', '用户设定');
}

// ===== 全局正则库(IMPHUB ⑥)与综合导出(bundle v1) =====

/** GET /api/regex-scripts:读取全局正则库(整体;跨角色生效的显示层正则) */
export async function getRegexScripts(): Promise<RegexScript[]> {
  const data = await request<{ ok: boolean; scripts: RegexScript[] }>('/regex-scripts');
  return checkedRegexScripts(data);
}

/** PUT /api/regex-scripts:全量替换全局正则库(启停/删除/导入都走整体写)。
 *  条目宽进:取不到查找模式的条目由后端跳过,`skipped` 如实回报。 */
export async function saveRegexScripts(
  scripts: unknown[],
): Promise<{ count: number; skipped: number; scripts: RegexScript[] }> {
  const data = await request<{ ok: boolean; count: number; skipped: number; scripts: RegexScript[] }>(
    '/regex-scripts',
    { method: 'PUT', body: JSON.stringify({ scripts }) },
  );
  const saved = checkedRegexScripts(data);
  if (data.count !== saved.length || !Number.isInteger(data.skipped) || data.skipped < 0 ||
      data.count + data.skipped !== scripts.length) {
    throw new Error('服务返回的正则数量与提交内容不符，请重新读取后核对。');
  }
  return { count: data.count, skipped: data.skipped, scripts: saved };
}

export async function exportBundle(): Promise<{ bundle: KedaiImportBundle; warnings: string[] }> {
  const data = await request<{ ok: boolean; bundle: KedaiImportBundle; warnings: string[] }>(
    '/export/bundle',
  );
  return { bundle: data.bundle, warnings: data.warnings ?? [] };
}

// ===== Token 计数 =====

export async function countTokens(messages: CountedMessage[], model?: string): Promise<number> {
  if (!messages.length) return 0;
  const history = takeHistoryCount(messages);
  if (history) {
    try {
      const data = await request<unknown>('/token/count', {
        method: 'POST',
        body: JSON.stringify({ history, model }),
      });
      return requireNumberField(data, 'total', 'Token 计数');
    } catch (error) {
      // 另一窗口改过消息，或切到了旧服务。仍以当前页面的原文精确计数。
      if (!(error instanceof ApiError) || ![400, 409, 422].includes(error.status)) throw error;
    }
  }
  const data = await request<unknown>('/token/count', {
    method: 'POST',
    // 只发送计数服务实际读取的消息字段。历史记录还带有显示副本、图片和滑动版本。
    body: JSON.stringify({
      messages: messages.map(({ role, content, reasoning_content, tool_calls }) => ({
        role, content, reasoning_content, tool_calls,
      })),
      model,
    }),
  });
  // 形状闸门:token 计数直接参与上下文水位计算,undefined 会污染后续算术
  return requireNumberField(data, 'total', 'Token 计数');
}

/** GET /api/token/session-total:当前会话累计 token */
export async function getSessionTotalTokens(sessionId: string): Promise<number> {
  const data = await request<unknown>(`/token/session-total?session_id=${encodeURIComponent(sessionId)}`);
  return requireNumberField(data, 'total_tokens', '会话 Token 累计');
}

/** GET /api/token/global-total:全局累计 token */
export async function getGlobalTotalTokens(): Promise<number> {
  const data = await request<unknown>('/token/global-total');
  return requireNumberField(data, 'total_tokens', '全局 Token 累计');
}
