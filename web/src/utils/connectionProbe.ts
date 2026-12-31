import type { testConnect } from '../api/settings';

type Report = Awaited<ReturnType<typeof testConnect>>;
type Feedback = { kind: 'ok' | 'info' | 'err'; text: string };

export const manualModelHelp = '没有可用模型列表或列表不完整。可手动填写服务商提供的模型名，再保存并试发消息。';

/** 只呈现本机识别的状态，不回显上游响应、地址或请求参数。 */
export function probeFailure(detail: unknown, status?: number | null): Feedback {
  const message = detail instanceof Error ? detail.message : typeof detail === 'string' ? detail : '';
  const code = status ?? Number(message.match(/\b([45]\d\d)\b/)?.[1]);
  const prefix = Number.isInteger(code) && code >= 400 && code < 600 ? `上游 ${code}。` : '';
  let hint: string;
  if (code === 401 || code === 403 || /认证失败/.test(message)) {
    hint = '请检查密钥是否有效，以及账号是否有访问权限。';
  } else if (code === 400 || code === 404 || code === 405) {
    hint = '请核对接口地址和「高级设置」中的接口格式。部分服务不提供模型列表，可手动填写模型名。';
  } else if (code === 429) {
    hint = '请求过于频繁或额度不足。请先核对服务商额度，稍后再试。';
  } else if (/超时|timeout|timed out/i.test(message)) {
    hint = '请求超时。请检查网络和服务状态后重试。';
  } else if (code >= 500) {
    hint = '服务暂时不可用，请确认服务状态后重试。';
  } else if (/不可达|network|failed to fetch/i.test(message)) {
    hint = '网络不可达。请检查接口地址和当前设备的网络。';
  } else {
    hint = '未能读取模型列表。请核对接口地址、接口格式和访问权限。';
  }
  return { kind: 'err', text: prefix + hint };
}

export function connectionProbeSummary(res: Report, simulated = false): Feedback {
  if (!res || res.ok !== true || res.authenticated === false || res.endpoint_reachable === false ||
      (res.http_status != null && (res.http_status < 200 || res.http_status >= 300))) {
    return probeFailure(res?.message, res?.http_status);
  }
  if (simulated) return { kind: 'info', text: '这是模拟连接，未请求外部服务。实际对话请先添加服务商连接。' };
  if (res.fallback_used || !Array.isArray(res.models) || !res.models.length ||
      !res.models.every(model => typeof model === 'string' && model.trim()) ||
      (res.fallback_used == null && /回退|列表无效/.test(res.message))) {
    return { kind: 'info', text: manualModelHelp };
  }
  return { kind: 'ok', text: `可读取模型列表（${res.models.length} 个）。本次未保存设置，也未验证实际对话。` };
}
