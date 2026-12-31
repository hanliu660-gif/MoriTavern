// 全栈生图系统前端 API 客户端（对应后端 /api/image-gen/*）。
import { authorizedFetch, BASE, ApiError, apiErrorMessage } from './client';

export type ImageProviderKind =
  | 'openai_compat'
  | 'gemini_native'
  | 'novelai'
  | 'sd_webui'
  | 'comfyui';

export interface ImageGenProfile {
  id: string;
  name: string;
  provider: ImageProviderKind;
  base_url: string;
  api_key: string;
  has_api_key: boolean;
  model: string;
  width: number;
  height: number;
  resolution_preset?: 'fast' | 'standard' | 'hd' | 'custom' | string;
  steps: number;
  cfg_scale: number;
  sampler: string;
  scheduler: string;
  openai_fallback_chat: boolean;
  openai_use_edits_with_refs: boolean;
  timeout_secs: number;
  gemini_image_size: string;
  gemini_use_refs?: boolean;
  nai_version: string;
  nai_smea: boolean;
  nai_smea_dyn: boolean;
  nai_quality_toggle: boolean;
  nai_uc_preset: number;
  nai_cfg_rescale: number;
  sd_enable_hr: boolean;
  sd_hr_scale: number;
  sd_hr_upscaler: string;
  sd_denoising_strength: number;
  comfy_workflow_id: string;
  extra: Record<string, unknown>;
}

export interface PromptDirectorConfig {
  enabled: boolean;
  auto_after_reply: boolean;
  connection_id: string;
  model_override: string;
  use_tool_call_wrap: boolean;
  target_dialect: 'auto' | 'natural' | 'danbooru' | string;
  max_images_per_turn: number;
  system_prompt_override: string;
}

export interface TagRulesConfig {
  parse_images_tag: boolean;
  parse_starlight_tag: boolean;
  parse_illust_tag: boolean;
  custom_regex: string;
  strip_from_context: boolean;
  auto_generate_inline_tags: boolean;
}

export interface RoutePolicyConfig {
  enabled: boolean;
  sfw_profile_id: string;
  nsfw_profile_id: string;
  nsfw_keywords: string;
}

export interface StylePreset {
  id: string;
  name: string;
  description: string;
  prefix: string;
  suffix: string;
  negative: string;
  aspect_override: string;
}

export interface CharacterOutfit {
  name: string;
  tags: string;
}

export interface CharacterDnaEntry {
  id: string;
  name: string;
  aliases: string[];
  character_id: string;
  permanent_tags: string;
  outfits: CharacterOutfit[];
  active_outfit: string;
}

export interface NaiVibeItem {
  id: string;
  name: string;
  enabled: boolean;
  encoding: string;
  strength: number;
  information_extracted: number;
}

export interface NaiVibeGroup {
  id: string;
  name: string;
  items: NaiVibeItem[];
}

export interface NaiReferenceItem {
  id: string;
  name: string;
  enabled: boolean;
  image_id: string;
  ref_type: 'character' | 'style' | 'character_and_style' | 'outfit' | string;
  strength: number;
  prefer_same_outfit: boolean;
}

export interface ComfyNodeBindings {
  positive_node: string;
  positive_field: string;
  negative_node: string;
  negative_field: string;
  width_node: string;
  width_field: string;
  height_node: string;
  height_field: string;
  seed_node: string;
  seed_field: string;
  steps_node: string;
  steps_field: string;
  cfg_node: string;
  cfg_field: string;
  image_node: string;
  image_field: string;
  mask_node: string;
  mask_field: string;
  denoise_node: string;
  denoise_field: string;
}

export interface ComfyWorkflowTemplate {
  id: string;
  name: string;
  workflow_json: string;
  bindings: ComfyNodeBindings;
}

export interface ImageDisplayConfig {
  layout: 'inline' | 'bottom' | string;
  default_aspect: string;
  output_format: 'original' | 'png' | 'jpeg' | 'webp' | string;
  jpeg_quality: number;
  max_concurrency: number;
  confirm_anlas_spend: boolean;
  privacy_blur_default: boolean;
  show_caption: boolean;
}

export interface ImageGenConfig {
  version: number;
  enabled: boolean;
  active_profile_id: string;
  profiles: ImageGenProfile[];
  director: PromptDirectorConfig;
  tag_rules: TagRulesConfig;
  routing: RoutePolicyConfig;
  style_presets: StylePreset[];
  active_style_id: string | null;
  character_dna: CharacterDnaEntry[];
  nai_vibes: NaiVibeGroup[];
  active_vibe_group_id: string | null;
  nai_references: NaiReferenceItem[];
  comfy_workflows: ComfyWorkflowTemplate[];
  display: ImageDisplayConfig;
}

export interface GeneratedImageItem {
  id: string;
  mime: string;
  width: number;
  height: number;
  aspect: string;
  prompt: string;
  negative_prompt: string;
  raw_scene?: string;
  caption?: string;
  provider: string;
  model: string;
  seed: number;
  rating?: string;
  elapsed_ms: number;
  created_at: string;
}

export interface GeneratedImageSlot {
  slot_id: string;
  swipe_index: number;
  anchor_text?: string;
  position: 'inline' | 'bottom' | string;
  active_index: number;
  items: GeneratedImageItem[];
}

export interface GenerateResult {
  job_id: string;
  slot_id: string;
  item: GeneratedImageItem;
  slots: GeneratedImageSlot[];
  routed_by_policy: boolean;
}

export interface DirectGenerateResult {
  job_id: string;
  item: GeneratedImageItem;
  image_ref: { id: string; name: string; mime: string };
}

export interface GalleryEntry {
  session_id: string;
  session_title: string;
  character_id: string;
  character_name: string;
  message_id: number;
  slot_id: string;
  swipe_index: number;
  item: GeneratedImageItem;
}

export interface ComfyBindingDiffItem {
  role: string;
  node_id: string;
  class_type: string;
  field: string;
  current_preview: string;
}

export interface ComfyBindingProposal {
  bindings: ComfyNodeBindings;
  diff: ComfyBindingDiffItem[];
  used_llm: boolean;
}

type SpendCode = 'ANLAS_CONFIRM_REQUIRED' | 'IMAGE_SPEND_CONFIRM_REQUIRED' | 'MODEL_SPEND_CONFIRM_REQUIRED';

export class ImageSpendRequired extends ApiError {
  constructor(readonly confirmationId: string, message: string, code: SpendCode = 'ANLAS_CONFIRM_REQUIRED') {
    super(409, code, message, message);
  }
}

async function parseJsonOrThrow<T>(res: Response): Promise<T> {
  if (res.ok) return (await res.json()) as T;
  let body: { error?: string; code?: string; confirmation_id?: string; reason?: string } = {};
  try {
    body = (await res.json()) ?? {};
  } catch {
    // 非 JSON 响应走通用提示
  }
  const { code } = body;
  const msg = typeof body.error === 'string' && body.error.trim() ? body.error.trim() : undefined;
  if (res.status === 409 && (code === 'ANLAS_CONFIRM_REQUIRED' || code === 'IMAGE_SPEND_CONFIRM_REQUIRED' ||
      code === 'MODEL_SPEND_CONFIRM_REQUIRED')) {
    const id = body.confirmation_id;
    const summary = msg || (typeof body.reason === 'string' && body.reason.trim());
    if (typeof id !== 'string' || !id.trim() || id !== id.trim() || !summary || summary.length > 4096) {
      throw new Error('本次费用确认信息不完整，已停止。请检查服务版本后重试。');
    }
    throw new ImageSpendRequired(id, summary, code);
  }
  throw new ApiError(res.status, code, msg, msg || apiErrorMessage(res.status, code, msg));
}

export type ImageSpendTargets = {
  direct: DirectGenerateResult;
  message: GenerateResult;
  rewrite: GenerateResult;
  inpaint: GenerateResult;
  dna: CharacterDnaEntry;
  style: { style: StylePreset; extracted_meta: boolean };
  comfy: { workflow_json: string; proposal: ComfyBindingProposal };
};

const spendEndpoints = {
  direct: 'test', message: 'generate', rewrite: 'rewrite', inpaint: 'inpaint',
  dna: 'extract-dna', style: 'absorb-style', comfy: 'comfy/analyze',
} as const;

/** 只回传本次决定。画面、模型参数和费用估算由本机服务按编号保留。 */
export async function submitImageSpend<K extends keyof ImageSpendTargets>(
  target: K, id: string, approved: boolean, rewriteImage = false,
): Promise<ImageSpendTargets[K] | null> {
  const endpoint = target === 'rewrite' && rewriteImage ? 'generate' : spendEndpoints[target];
  const res = await authorizedFetch(`${BASE}/image-gen/${endpoint}`, {
    method: 'POST',
    body: JSON.stringify({ confirmation_id: id, confirmed_spend: approved }),
  });
  if (!approved) {
    if (!res.ok) await parseJsonOrThrow(res);
    return null;
  }
  return readImageResult(target, res);
}

async function readImageResult<K extends keyof ImageSpendTargets>(
  target: K, res: Response,
): Promise<ImageSpendTargets[K]> {
  const incomplete = new Error('未收到完整结果。请先检查记录与额度，避免重复扣费。');
  if (res.status === 202 || res.status === 204) throw incomplete;
  const data = await parseJsonOrThrow<{
    ok?: boolean;
    result?: DirectGenerateResult | GenerateResult;
    dna?: CharacterDnaEntry;
    style?: StylePreset;
    extracted_meta?: boolean;
    workflow_json?: string;
    proposal?: ComfyBindingProposal;
  }>(res).catch((error: unknown) => {
    if (error instanceof SyntaxError) throw incomplete;
    throw error;
  });
  if (!data || data.ok === false) throw incomplete;
  const { result, dna, style, extracted_meta, workflow_json, proposal } = data;
  if (target === 'dna') {
    if (!dna?.id || !dna.name || !Array.isArray(dna.aliases) || !Array.isArray(dna.outfits)) throw incomplete;
    return dna as ImageSpendTargets[K];
  }
  if (target === 'style') {
    if (!style?.id || !style.name || typeof extracted_meta !== 'boolean') throw incomplete;
    return { style, extracted_meta } as ImageSpendTargets[K];
  }
  if (target === 'comfy') {
    if (!workflow_json || !proposal?.bindings || !Array.isArray(proposal.diff)) throw incomplete;
    return { workflow_json, proposal } as ImageSpendTargets[K];
  }
  if (!result?.item?.id || (target !== 'direct' && (!('slots' in result) || !Array.isArray(result.slots)))) {
    throw incomplete;
  }
  return result as ImageSpendTargets[K];
}

function checkedImageConfig(config: ImageGenConfig): ImageGenConfig {
  const isEntry = (item: unknown) => item !== null && typeof item === 'object' && !Array.isArray(item);
  if (!config || !Number.isFinite(config.version) || typeof config.enabled !== 'boolean' ||
      typeof config.active_profile_id !== 'string' ||
      ![config.director, config.routing, config.tag_rules, config.display].every(isEntry) ||
      typeof config.director.enabled !== 'boolean' || typeof config.director.connection_id !== 'string' ||
      typeof config.director.model_override !== 'string' || typeof config.routing.enabled !== 'boolean' ||
      typeof config.routing.sfw_profile_id !== 'string' || typeof config.routing.nsfw_profile_id !== 'string' ||
      typeof config.display.default_aspect !== 'string' || typeof config.display.confirm_anlas_spend !== 'boolean' ||
      ![config.profiles, config.style_presets, config.character_dna, config.nai_vibes,
        config.nai_references, config.comfy_workflows].every(rows => Array.isArray(rows) && rows.every(isEntry)) ||
      !config.profiles.every(p => typeof p.id === 'string' && typeof p.name === 'string' &&
        typeof p.provider === 'string' && typeof p.model === 'string' && typeof p.base_url === 'string' &&
        [p.width, p.height, p.steps].every(Number.isFinite))) {
    throw new Error('生图设置响应格式异常，保留当前配置。');
  }
  return config;
}

export async function getImageGenConfig(): Promise<ImageGenConfig> {
  const res = await authorizedFetch(`${BASE}/image-gen/config`, { method: 'GET' }, false);
  const data = await parseJsonOrThrow<{ config: ImageGenConfig }>(res);
  return checkedImageConfig(data.config);
}

export async function updateImageGenConfig(config: ImageGenConfig): Promise<ImageGenConfig> {
  const res = await authorizedFetch(`${BASE}/image-gen/config`, {
    method: 'PUT',
    body: JSON.stringify({ config }),
  });
  const data = await parseJsonOrThrow<{ ok: boolean; config: ImageGenConfig }>(res);
  if (data?.ok !== true || !data.config) throw new Error('服务未确认生图设置已保存，请重试。');
  return checkedImageConfig(data.config);
}

export async function probeImageGenProfile(profileId: string): Promise<{
  ok: boolean;
  http_status?: number;
  models?: string[];
  samplers?: string[];
  anlas?: number;
  message?: string;
}> {
  const res = await authorizedFetch(`${BASE}/image-gen/probe`, {
    method: 'POST',
    body: JSON.stringify({ profile_id: profileId }),
  });
  return parseJsonOrThrow(res);
}

export async function generateImageDirect(payload: {
  prompt: string;
  negative_prompt?: string;
  aspect?: string;
  profile_id?: string;
  style_id?: string;
  seed?: number;
  caption?: string;
  job_id?: string;
  ignore_references?: boolean;
}): Promise<DirectGenerateResult> {
  const res = await authorizedFetch(`${BASE}/image-gen/test`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('direct', res);
}

export async function generateImageForMessage(payload: {
  session_id: string;
  message_id: number;
  slot_id?: string;
  swipe_index?: number;
  anchor_text?: string;
  prompt_override?: string;
  negative_override?: string;
  caption_override?: string;
  aspect_override?: string;
  profile_id_override?: string;
  style_id_override?: string;
  seed_override?: number;
  position?: string;
  job_id?: string;
}): Promise<GenerateResult> {
  const res = await authorizedFetch(`${BASE}/image-gen/generate`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('message', res);
}

export async function cancelImageGenJob(jobId: string): Promise<boolean> {
  const res = await authorizedFetch(`${BASE}/image-gen/cancel/${encodeURIComponent(jobId)}`, {
    method: 'POST',
  });
  const data = await parseJsonOrThrow<{ ok?: boolean; cancelled?: boolean }>(res);
  return data?.ok === true && data.cancelled === true;
}

export async function mutateMessageImageSlot(
  sessionId: string,
  messageId: number,
  payload: { slot_id: string; action: 'select' | 'delete_item' | 'delete_slot'; index?: number },
): Promise<GeneratedImageSlot[]> {
  const res = await authorizedFetch(
    `${BASE}/image-gen/messages/${encodeURIComponent(sessionId)}/${messageId}/slot`,
    { method: 'PATCH', body: JSON.stringify(payload) },
  );
  const data = await parseJsonOrThrow<{ slots: GeneratedImageSlot[] }>(res);
  return data.slots;
}

export async function rewriteImageSlot(payload: {
  job_id?: string;
  session_id: string;
  message_id: number;
  slot_id: string;
  original_prompt: string;
  original_negative?: string;
  instruction: string;
  aspect?: string;
  profile_id?: string;
}): Promise<GenerateResult> {
  const res = await authorizedFetch(`${BASE}/image-gen/rewrite`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('rewrite', res);
}

export async function extractCharacterDna(characterId: string): Promise<CharacterDnaEntry> {
  const res = await authorizedFetch(`${BASE}/image-gen/extract-dna`, {
    method: 'POST',
    body: JSON.stringify({ character_id: characterId }),
  });
  return readImageResult('dna', res);
}

export async function fetchDefaultImageStyles(): Promise<StylePreset[]> {
  const res = await authorizedFetch(`${BASE}/image-gen/default-styles`, { method: 'GET' }, false);
  const data = await parseJsonOrThrow<{ styles: StylePreset[] }>(res);
  return data.styles ?? [];
}

export async function absorbImageStyle(payload: {
  prompt_text?: string;
  image_data_url?: string;
  name_hint?: string;
}): Promise<{ style: StylePreset; extracted_meta: boolean }> {
  const res = await authorizedFetch(`${BASE}/image-gen/absorb-style`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('style', res);
}

export interface ImageGalleryQuery {
  session_id?: string;
  character_id?: string;
  rating?: string;
  limit?: number;
  local_history?: boolean;
  offset?: number;
}

export async function fetchImageGallery(params?: ImageGalleryQuery): Promise<{
  items: GalleryEntry[]; total: number; local_history?: boolean;
}> {
  const q = new URLSearchParams();
  if (params?.session_id) q.set('session_id', params.session_id);
  if (params?.character_id) q.set('character_id', params.character_id);
  if (params?.rating && params.rating !== 'all') q.set('rating', params.rating);
  if (params?.limit) q.set('limit', String(params.limit));
  if (params?.local_history) {
    q.set('local_history', 'true');
    q.set('offset', String(params.offset ?? 0));
  }
  const suffix = q.toString() ? `?${q.toString()}` : '';
  const res = await authorizedFetch(`${BASE}/image-gen/gallery${suffix}`, { method: 'GET' }, false);
  const result = await parseJsonOrThrow<{ items: GalleryEntry[]; total: number; local_history?: boolean }>(res);
  // 旧服务可能忽略筛选并返回所有作品。需收到明确的历史范围回执才能展示未分类图片。
  if (!Array.isArray(result?.items) || !Number.isSafeInteger(result.total) || result.total < 0 ||
      result.items.some(entry => !entry?.item?.id) || (result.local_history === true) !== !!params?.local_history) {
    throw new Error('没有收到匹配当前范围的图片列表，请重新加载。');
  }
  return result;
}

export async function downloadIllustratedBookHtml(sessionId: string): Promise<string> {
  const res = await authorizedFetch(
    `${BASE}/image-gen/export/${encodeURIComponent(sessionId)}`,
    { method: 'GET' },
    false,
  );
  if (!res.ok) throw new ApiError(res.status, undefined, undefined, `导出失败 ${res.status}`);
  return res.text();
}

export async function analyzeComfyWorkflow(payload: {
  workflow_json?: string;
  png_base64?: string;
  use_llm?: boolean;
}): Promise<{ workflow_json: string; proposal: ComfyBindingProposal }> {
  const res = await authorizedFetch(`${BASE}/image-gen/comfy/analyze`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('comfy', res);
}

export async function parseNaiVibeFile(rawJson: string, fallbackName: string): Promise<NaiVibeItem[]> {
  const res = await authorizedFetch(`${BASE}/image-gen/nai/parse-vibe`, {
    method: 'POST',
    body: JSON.stringify({ raw_json: rawJson, fallback_name: fallbackName }),
  });
  const data = await parseJsonOrThrow<{ items: NaiVibeItem[] }>(res);
  return data.items;
}

export async function uploadNaiReferenceImage(
  name: string,
  dataUrl: string,
): Promise<{ id: string; name: string; mime: string }> {
  const res = await authorizedFetch(`${BASE}/image-gen/nai/upload-reference`, {
    method: 'POST',
    body: JSON.stringify({ name, data_url: dataUrl }),
  });
  const data = await parseJsonOrThrow<{ image_ref: { id: string; name: string; mime: string } }>(res);
  return data.image_ref;
}

export async function inpaintImageSlot(payload: {
  job_id?: string;
  session_id: string;
  message_id: number;
  slot_id: string;
  source_image_id: string;
  mask_base64: string;
  prompt: string;
  negative_prompt?: string;
  denoising_strength?: number;
  profile_id?: string;
  seed?: number;
}): Promise<GenerateResult> {
  const res = await authorizedFetch(`${BASE}/image-gen/inpaint`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return readImageResult('inpaint', res);
}
