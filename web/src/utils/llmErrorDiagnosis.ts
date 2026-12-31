// 跨渠道错误诊断。只使用上游明确提供的信息，原始错误由消息条单独展示。
// 覆盖常见 200/400/401/403/404/429/499/502/503/504/524 与网络断连指纹。

export type DiagnosisAction = 'lower_reasoning' | 'open_connections';

export interface LlmErrorDiagnosis {
  /** 简短归因标签 */
  title: string;
  /** 一句话人话排查建议 */
  tip: string;
  /** 可选一键快捷动作 */
  action?: DiagnosisAction;
  actionLabel?: string;
}

export function hasAntiTruncPrefix(modelName?: string | null): boolean {
  if (!modelName) return false;
  return modelName.includes('抗截断');
}

// 优先使用结构化状态码，避免把请求 ID、端口或 token 数当成 HTTP 错误。
function httpStatus(code: string, message: string): number | undefined {
  const explicit = /^http[_ -]?([45]\d{2})$/.exec(code);
  if (explicit) return Number(explicit[1]);
  const embedded = /(?:\bhttp(?:\/\d(?:\.\d)?)?|\bstatus(?: code)?|状态码|返回)[\s:_：=-]*([45]\d{2})\b/.exec(message);
  if (embedded) return Number(embedded[1]);
  const leading = /^([45]\d{2})\b(?!\s*(?:tokens?|ms|bytes?)\b)/.exec(message);
  return leading ? Number(leading[1]) : undefined;
}

export function diagnoseLlmError(input: {
  message: string;
  code?: string;
  model?: string;
  reasoningEffort?: string;
}): LlmErrorDiagnosis | null {
  const msg = (input.message || '').trim();
  const lower = msg.toLowerCase();
  const code = (input.code || '').toLowerCase();
  const status = httpStatus(code, lower);

  if (lower.includes('prohibited_content')) {
    return {
      title: '触发上游安全拦截',
      tip: '上游拒绝了这次请求，请查看原始错误和当前服务的内容要求。',
    };
  }

  if (lower.includes('budget 0 is invalid') || lower.includes('only works in thinking mode')) {
    return {
      title: '模型强制要求开启思考',
      tip: '该思考模型不支持 0 思考预算；请把思考档位设为「低 / 中 / 高」，并清除连接中的 thinking_budget: 0。',
      action: 'lower_reasoning',
      actionLabel: '切为低思考',
    };
  }

  if (lower.includes('requests ending with a model turn')) {
    return {
      title: '预设末尾预填充冲突',
      tip: '上游拒绝以 assistant/model 角色收尾的提示词，请检查预设末尾条目或关闭插件预填充后重试。',
    };
  }

  if (lower.includes('not valid json')) {
    return {
      title: '请求体 JSON 异常',
      tip: '请检查连接配置或预设中的自定义附加参数，清空异常参数后重试。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (msg.includes('拒绝当前输入') || lower.includes('input_moderation')) {
    return {
      title: '触发输入侧审核',
      tip: '直接重抽通常无效，建议微调最后一条消息中的敏感措辞后再发。',
    };
  }

  if (/tokens allowed \d+/.test(lower)) {
    return {
      title: '请求长度受限',
      tip: '请核对当前模型的上下文和输出上限，缩短历史或减少预留输出后重试。',
    };
  }

  if (lower.includes('verify-account') || lower.includes('account must be verified')) {
    return { title: '上游要求验证账号', tip: '请在当前服务的账号页面检查验证状态。' };
  }

  if (lower.includes('user location is not supported') || lower.includes('region not supported')) {
    return { title: '服务地区受限', tip: '请核对该服务支持的地区。' };
  }

  if (status === 401 || (!status && /\bunauthorized\b/.test(lower))) {
    return {
      title: '身份验证失败（401）',
      tip: '请检查当前连接的 API 密钥、接口地址和认证方式。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (status === 403 || (!status && lower.includes('caller does not have permission'))) {
    return {
      title: status ? '访问被拒绝（403）' : '调用权限不足',
      tip: '请确认当前连接有权限使用所选模型和接口。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (status === 404) {
    return {
      title: '未找到接口或模型（404）',
      tip: '请核对当前连接的接口地址、请求格式和模型名称。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (status === 429 || (!status && lower.includes('too many requests'))) {
    if (lower.includes('prepayment credits') || lower.includes('insufficient_quota')) {
      return {
        title: '上游提示额度不足',
        tip: '请检查当前连接可用的余额和配额。',
      };
    }
    return {
      title: '请求受限（429）',
      tip: '请按服务端提示稍后重试。如反复出现，请查看当前连接的频率限制和剩余额度。',
    };
  }

  if (status === 499 || status === 502) {
    const title = status === 502 ? '网关异常（502）' : '请求中途断开（499）';
    const tip = status === 502
      ? '网关未能从上游取得有效响应。请稍后重试，持续失败时检查当前接口和上游服务是否可用。'
      : '请求完成前连接已关闭。请检查网络、客户端取消操作和代理超时设置。';
    return {
      title,
      tip: hasAntiTruncPrefix(input.model) ? tip + '模型名含「抗截断」，可同时检查预设中是否重复启用该功能。' : tip,
    };
  }

  if (status === 503 || (!status && (lower.includes('high demand') || lower.includes('service is currently unavailable')))) {
    return { title: '上游服务暂不可用（503）', tip: '请稍后重试。持续失败时，请检查服务状态和所选模型是否可用。' };
  }

  if (status === 504 || status === 524 || (!status && (code === 'timeout' || /超时|timed? out|timeout/.test(lower)))) {
    return {
      title: '首字或传输超时' + (status ? `（${status}）` : ''),
      tip: '请检查网络和上游响应时间。长请求可尝试缩短上下文或降低思考强度。',
      action: input.reasoningEffort !== 'low' ? 'lower_reasoning' : undefined,
      actionLabel: '一键降为低思考',
    };
  }

  if (lower.includes('resign_no_page_send')) {
    return { title: '上游未能发送请求', tip: '请检查当前服务的运行状态和原始错误。' };
  }

  if (!status && (code === 'network_error'
    || /econnreset|connection reset|network_error|\bdns\b|connect(?:ion)? (?:failed|refused)|econnrefused|failed to connect|socket hang up/.test(lower))) {
    return {
      title: '网络连接异常',
      tip: '请检查网络、当前接口地址和域名解析，确认服务可以访问。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  return null;
}
