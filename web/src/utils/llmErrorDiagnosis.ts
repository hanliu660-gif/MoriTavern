// 公益站 / PG / 上游 LLM 报错智能诊断与抗截断冲突识别（纯函数，零副作用）。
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

export function diagnoseLlmError(input: {
  message: string;
  code?: string;
  model?: string;
  reasoningEffort?: string;
}): LlmErrorDiagnosis | null {
  const msg = (input.message || '').trim();
  const lower = msg.toLowerCase();
  const code = (input.code || '').toLowerCase();
  const model = input.model || '';
  const isAntiTruncModel = hasAntiTruncPrefix(model);

  if (lower.includes('prohibited_content')) {
    return {
      title: '触发上游安全拦截',
      tip: '建议把思考强度降到「低」（思考过程不走抗截断编码易撞甲），或更换更稳的破限预设。',
      action: input.reasoningEffort !== 'low' ? 'lower_reasoning' : undefined,
      actionLabel: '一键降为低思考',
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

  if (lower.includes('tokens allowed 131072')) {
    return {
      title: '预设特征命中风控',
      tip: '当前预设正文被上游风控标记，请更换一套预设或调整系统提示词结构。',
    };
  }

  if (lower.includes('verify-account') || lower.includes('account must be verified')) {
    return {
      title: 'Google 账号触发风控验证',
      tip: '请在浏览器打开 aistudio.google.com/verify-account 完成账号验证（建议绑手机或两步验证）。',
    };
  }

  if (lower.includes('user location is not supported') || lower.includes('region not supported')) {
    return {
      title: '代理节点地区不支持',
      tip: '当前代理节点所在地区被上游屏蔽，请切换美/日/新等可用节点后重试。',
    };
  }

  if (lower.includes('caller does not have permission')) {
    return {
      title: '账号无该模型权限',
      tip: '请确认浏览器 PG 页面的 Google 账号等级（如 Pro 权限与年龄验证），或更换可用模型/节点。',
    };
  }

  if (lower.includes('bootstrap_timeout') || lower.includes('resign_no_page_send')) {
    return {
      title: 'PG 执行页假死（504）',
      tip: '多由前置 403 引发：请先排查 403，再「彻底关闭并重启浏览器」重新打开 PG 保活页（仅刷新无效）。',
    };
  }

  if (lower.includes('401') || lower.includes('unauthorized')) {
    return {
      title: 'API Key 或凭证失效',
      tip: '请核对公益站 API Key 是否已重置，并在浏览器刷新 PG 挂载页（必要时清缓存重登）。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (lower.includes('429') || lower.includes('too many requests')) {
    if (lower.includes('prepayment credits') || lower.includes('depleted')) {
      return {
        title: '共享代理节点限流（429）',
        tip: '不是你的账号没额度，而是当前共享梯子节点被限速了，换一个代理地区节点即可恢复。',
      };
    }
    return {
      title: '达到频率或当日额度上限（429）',
      tip: '单号通常限 10～12 RPM，且每日请求数/Token 任一先到即耗尽（北京时间 16:00 重置）。',
    };
  }

  if (lower.includes('499') || lower.includes('502') || code === 'http_499' || code === 'http_502') {
    if (isAntiTruncModel) {
      return {
        title: '疑似「抗截断前缀」与预设冲突',
        tip: '当前模型名含「抗截断」，若预设里也开了内置抗截断（尤其工具调用类）会撞车狂报 499/502；请关掉预设抗截断，或换无前缀/假流式模型。',
      };
    }
    if (lower.includes('502') || code === 'http_502') {
      return {
        title: '网关异常（502）',
        tip: '秒报 502 请检查浏览器是否开启了 AdGuard 等广告拦截器（需放行 PG 页）；否则建议切「假流式」模型或换节点。',
      };
    }
    return {
      title: '请求超时取消（499）',
      tip: '长上下文易触达 124s 阈值，建议把思考降为「低」或切换「假流式」模型，并刷新浏览器 PG 页。',
      action: input.reasoningEffort !== 'low' ? 'lower_reasoning' : undefined,
      actionLabel: '一键降为低思考',
    };
  }

  if (lower.includes('524') || lower.includes('socket hang up') || code === 'timeout' || lower.includes('超时')) {
    return {
      title: '首字或传输超时（524 / 124s）',
      tip: '长文/高思考容易撞到代理 124s 断流：建议把思考降到「低」，或切换「假流式」模型（Kedai 已自动放宽假流式超时至 600 秒）。',
      action: input.reasoningEffort !== 'low' ? 'lower_reasoning' : undefined,
      actionLabel: '一键降为低思考',
    };
  }

  if (lower.includes('503') || lower.includes('high demand') || lower.includes('service is currently unavailable')) {
    return {
      title: '上游拥堵或单页冲突（503）',
      tip: '确认浏览器只装了 1 份 PG 脚本且只开了 1 个 AI Studio 标签页；若是上游拥堵，可压缩上下文、降思考或稍等重试。',
    };
  }

  if (lower.includes('404') || lower.includes('/generativeservice')) {
    return {
      title: '接口路径或上游瞬时 404',
      tip: '请确认连接方言为「Chat Completions（OpenAI 兼容）」，或刷新 PG 页后重试。',
      action: 'open_connections',
      actionLabel: '检查连接配置',
    };
  }

  if (
    lower.includes('econnreset')
    || lower.includes('connection reset')
    || lower.includes('network_error')
    || lower.includes('dns')
    || lower.includes('connect')
    || code === 'network_error'
  ) {
    return {
      title: '主域名连接受阻 / 疑似 DNS 污染',
      tip: '可在「连接配置」填入公益站备用镜像域名（主域名不通时 Kedai 自动无缝切换），或在桌面开启 TUN / DoH 加密 DNS。',
      action: 'open_connections',
      actionLabel: '去填备用域名',
    };
  }

  return null;
}
