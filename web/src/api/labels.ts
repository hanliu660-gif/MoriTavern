import type { ApiStyle, ConnectorType, ToolRisk } from './types';

/** 连接器类型 → 展示文案(多套连接批次)。
 *  键来自后端 `connectors::available_connector_types()`(非联合类型可穷尽),
 *  故按 MESSAGE_KIND_LABELS 先例用 `Record<string, string>`,未登记项原样展示。 */
export const CONNECTOR_TYPE_LABELS: Record<string, string> = {
  'openai-compatible': 'OpenAI 兼容',
  mock: '演示(Mock)',
};

/** 连接器类型下拉顺序(与后端定义顺序一致,便于对照) */
export const CONNECTOR_TYPE_ORDER: ConnectorType[] = ['openai-compatible', 'mock'];

/** 连接能力位 → 展示文案与说明(2026-10-02 视觉能力包 D1;2026-10-03 VISION-L6 收口)。
 *  键与后端 `ConnectionProfile` 的 supports_* / image_auto_split 字段一一对应;
 *  `reserved` = 效果面暂无消费、勾选不改变行为(如实标注,避免「勾了没反应」的困惑)。 */
export interface ConnectionCapabilityMeta {
  key:
    | 'supports_vision'
    | 'supports_structured_output'
    | 'supports_prefix_completion'
    | 'supports_mid_conversation_system'
    | 'image_auto_split';
  label: string;
  tip: string;
  reserved?: boolean;
}

/** 勾选组展示顺序:先功能项、后预留项 */
export const CONNECTION_CAPABILITIES: ConnectionCapabilityMeta[] = [
  {
    key: 'supports_vision',
    label: '视觉输入',
    tip: '该连接对应模型可接收图像：聊天贴图、截图与视觉工具的图像会随请求发送。纯文本模型（不支持视觉）请勿勾选——未勾选时贴图不会随请求发送，避免无效报错。',
  },
  {
    key: 'image_auto_split',
    label: '大图自动拆分',
    tip: '对图像尺寸限制较严的端点（如 DeepSeek）：长边超过 1300px 的大图会在发送前自动等比切块，提升识别成功率。可直接接收大图的模型（如 Kimi / GPT-4o 等）无需勾选。',
  },
  {
    key: 'supports_structured_output',
    label: '结构化输出',
    tip: '勾选后，引擎的结构化产物调用（如变量状态更新）会随请求要求 JSON 模式（Chat Completions: response_format;Responses: text.format）。Anthropic 方言无等价参数，自动走提示词约定。',
  },
  {
    key: 'supports_prefix_completion',
    label: '前缀续写',
    tip: '预留能力位：已接入连接构建与指纹，引擎当前没有前缀续写生成路径，勾选暂不改变行为。',
    reserved: true,
  },
  {
    key: 'supports_mid_conversation_system',
    label: '中途系统插入',
    tip: '勾选后，对话中途插入的系统级内容（世界书 @INJECT、生成前激发条目）在 Anthropic / Responses 方言下就地以 user 消息承载（保留位置）；不勾选时这类内容上提合并到顶部系统提示。Chat Completions 方言本就原样透传。',
  },
];

/** 接口方言 → 展示文案(接口方言批次;键与后端 `connectors::openai_compatible` 取值域一致) */
export const API_STYLE_LABELS: Record<string, string> = {
  'chat-completions': 'OpenAI Chat Completions',
  responses: 'OpenAI Responses',
  anthropic: 'Anthropic Messages',
  gemini: 'Google Gemini 原生',
};

/** 接口方言下拉顺序(默认档在前) */
export const API_STYLE_ORDER: ApiStyle[] = ['chat-completions', 'responses', 'anthropic', 'gemini'];
/** 工具风险等级 → 展示文案(仅供本次确认卡使用)。
 *  穷尽校验同上:后端 `ToolRisk` 新增取值而此处漏配,`vue-tsc` 直接报错。 */
export const TOOL_RISK_LABELS = {
  safe: '安全',
  sensitive: '敏感',
  dangerous: '危险',
} satisfies Record<ToolRisk, string>;
