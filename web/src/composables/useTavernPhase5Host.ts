import { libraryScopedKey } from '../libraryScope';
// useTavernPhase5Host.ts — L2 懒加载共享宿主 RPC 引擎（RF 与 SB 共用，零首屏体积、零重复实现）。
// 覆盖：流式 generate/generateRaw + stopGenerationById/stopAllGeneration、TavernRegex 写回、
// Preset CRUD、世界书全量 CRUD（含聊天绑定世界书 getOrCreateChatWorldbook）。
import { authorizedFetch, BASE } from '../api/client';
import { askConfirm } from './useFeedback';
import { activatePreset, getPreset, listPresets, updatePreset } from '../api/presets';
import { saveRegexScripts } from '../api/settings';
import { pumpSseFrames } from '../api/stream';
import type { RegexScript, StPresetDocument, WorldBookEntry } from '../api/types';
import { getCharacterWorldEntries, saveCharacterWorldEntries } from '../api/worldbooks';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import { isHighPrivilegeScriptsEnabled } from '../utils/scriptPrivilege';
import { getActiveInjectedPromptsPayload, pruneOnceInjectedPrompts } from '../utils/tavernInjectedPrompts';
import { fromTavernRegex } from '../utils/tavernMacroLike';
import {
  fromV3OrV2WorldbookPatch,
  IFRAME_EVENTS,
  TAVERN_EVENTS,
  toV3WorldbookEntry,
  type TavernPresetSnapshot,
  type TavernRegex,
  type TavernRegexScope,
} from '../utils/tavernRuntimeTypes';
import {
  TAVERN_CALL_THROTTLED,
  TAVERN_CALL_TOTAL_MAX,
  TAVERN_CALL_WINDOW_MAX,
  TAVERN_CALL_WINDOW_MS,
} from './resourceFrameUtils';
import type { TavernRuntimeHub } from './useTavernRuntimeHub';

export interface HostMessageLike {
  role: string;
  content: string;
}

export interface TavernGenerateHostContext {
  characterId?: string | null;
  readMessages?: () => HostMessageLike[];
  runtimeHub?: TavernRuntimeHub;
  mode?: 'generate' | 'generateRaw';
}

export interface TavernGenerateResult {
  text: string;
  injected: string[];
  generationId: string;
}

const activeGenerations = new Map<string, AbortController>();
const OV_KEYS = [
  'world_info_before',
  'persona_description',
  'char_description',
  'char_personality',
  'scenario',
  'world_info_after',
  'dialogue_examples',
] as const;
const OV_KEY_SET = new Set<string>(OV_KEYS);
const FORBIDDEN_CUSTOM_API_KEYS = [
  'apiurl',
  'api_url',
  'url',
  'key',
  'api_key',
  'proxy_preset',
  'custom_include_headers',
];

function emitGenEvent(_hub: TavernRuntimeHub | undefined, name: string, ...args: unknown[]): void {
  broadcastCardEvent(name, ...args);
}

/** 严格拦截脚本通过 custom_api 指定任意外部 URL / 密钥 / 自定义头（SSRF 红线） */
export function assertSafeCustomApi(customApi: unknown): void {
  if (!customApi || typeof customApi !== 'object') return;
  const c = customApi as Record<string, unknown>;
  for (const k of FORBIDDEN_CUSTOM_API_KEYS) {
    const v = c[k];
    if ((typeof v === 'string' && v.trim()) || (v && typeof v === 'object' && Object.keys(v as object).length > 0)) {
      throw new Error(`安全策略禁止 custom_api.${k}`);
    }
  }
}

export function stopGenerationById(id: string, hub?: TavernRuntimeHub): boolean {
  const key = String(id ?? '');
  const ctrl = activeGenerations.get(key);
  if (!ctrl) return false;
  activeGenerations.delete(key);
  ctrl.abort(`生成 '${key}' 已停止`);
  emitGenEvent(hub, TAVERN_EVENTS.GENERATION_STOPPED, key);
  return true;
}

export function stopAllGeneration(hub?: TavernRuntimeHub): boolean {
  for (const [id, ctrl] of activeGenerations) {
    ctrl.abort(`生成 '${id}' 已停止`);
    emitGenEvent(hub, TAVERN_EVENTS.GENERATION_STOPPED, id);
  }
  activeGenerations.clear();
  return true;
}

export function getActiveGenerationCount(): number {
  return activeGenerations.size;
}

export function createGenerateRateLimiter() {
  let stamps: number[] = [];
  let total = 0;
  return {
    consume(): { ok: boolean; error?: string } {
      const now = Date.now();
      stamps = stamps.filter((t) => now - t < TAVERN_CALL_WINDOW_MS);
      if (stamps.length >= TAVERN_CALL_WINDOW_MAX || total >= TAVERN_CALL_TOTAL_MAX) {
        return { ok: false, error: TAVERN_CALL_THROTTLED };
      }
      stamps.push(now);
      total += 1;
      return { ok: true };
    },
    reset(): void {
      stamps = [];
      total = 0;
    },
  };
}

const normRole = (role: unknown): 'system' | 'user' | 'assistant' =>
  role === 'user' || role === 'assistant' ? role : 'system';
const numOrUndef = (v: unknown): number | undefined =>
  typeof v === 'number' && Number.isFinite(v) ? v : undefined;
const numOrNull = (v: unknown): number | null => numOrUndef(v) ?? null;

interface NormalizedInject {
  role: 'system' | 'user' | 'assistant';
  content: string;
  position: string;
  depth: number;
  order: number;
  should_scan?: boolean;
}

function applyInjectsToMessages(
  base: Array<{ role: string; content: string }>,
  injects: NormalizedInject[],
): Array<{ role: string; content: string }> {
  const out = base.slice();
  const active = injects
    .filter((i) => i.position !== 'none' && i.content.trim().length > 0)
    .sort((a, b) => b.depth - a.depth || a.order - b.order);
  for (const inj of active) {
    out.splice(Math.max(0, out.length - Math.max(0, inj.depth)), 0, { role: inj.role, content: inj.content });
  }
  return out;
}

/** 将 JSR generate / generateRaw 配置规范化为后端 /api/chat/generate-raw 请求体 */
export function buildGenerateRawPayload(
  rawArgs: unknown,
  ctx: TavernGenerateHostContext,
): { generationId: string; shouldStream: boolean; body: Record<string, unknown> } {
  const a = (rawArgs && typeof rawArgs === 'object' ? rawArgs : {}) as Record<string, unknown>;
  assertSafeCustomApi(a.custom_api);

  const generationId =
    typeof a.generation_id === 'string' && a.generation_id.trim()
      ? a.generation_id.trim()
      : typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `gen_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
  const shouldStream = a.should_stream === true || a.stream === true;
  const maxChatHistory =
    typeof a.max_chat_history === 'number' && Number.isFinite(a.max_chat_history)
      ? Math.max(0, Math.trunc(a.max_chat_history))
      : undefined;

  const overrides = (a.overrides && typeof a.overrides === 'object' ? a.overrides : {}) as Record<string, unknown>;
  const ovHistory = (overrides.chat_history && typeof overrides.chat_history === 'object'
    ? overrides.chat_history
    : null) as { prompts?: Array<{ role?: string; content?: string }> } | null;

  const resolveHistory = (): Array<{ role: string; content: string }> => {
    const raw = Array.isArray(ovHistory?.prompts) ? ovHistory.prompts : ctx.readMessages?.() ?? [];
    const mapped = raw
      .filter((p) => p && typeof p.content === 'string')
      .map((p) => ({ role: normRole(p.role), content: String(p.content) }));
    return maxChatHistory !== undefined ? mapped.slice(-maxChatHistory) : mapped;
  };

  const userInput = typeof a.user_input === 'string' ? a.user_input : '';
  const orderedPrompts = Array.isArray(a.ordered_prompts) ? a.ordered_prompts : undefined;
  let messages: Array<{ role: string; content: string }> = [];

  if (orderedPrompts) {
    for (const item of orderedPrompts) {
      if (typeof item === 'string') {
        const key = item.trim();
        if (key === 'chat_history') messages.push(...resolveHistory());
        else if (key === 'user_input') {
          if (userInput.trim()) messages.push({ role: 'user', content: userInput });
        } else if (OV_KEY_SET.has(key)) {
          const v = overrides[key];
          if (typeof v === 'string' && v.trim()) messages.push({ role: 'system', content: v });
        } else if (key) {
          messages.push({ role: 'system', content: item });
        }
      } else if (item && typeof item === 'object') {
        const rec = item as { role?: unknown; content?: unknown };
        if (typeof rec.content === 'string' && rec.content.length > 0) {
          messages.push({ role: normRole(rec.role), content: rec.content });
        }
      }
    }
  } else {
    for (const k of OV_KEYS) {
      if (typeof overrides[k] === 'string' && String(overrides[k]).trim()) {
        messages.push({ role: 'system', content: String(overrides[k]) });
      }
    }
    if (Array.isArray(ovHistory?.prompts) || maxChatHistory !== undefined) messages.push(...resolveHistory());
    for (const p of Array.isArray(a.__preset_prompts) ? a.__preset_prompts : []) {
      if (!p || typeof p !== 'object') continue;
      const rec = p as { role?: unknown; content?: unknown };
      if ((rec.role === 'user' || rec.role === 'system' || rec.role === 'assistant') && typeof rec.content === 'string') {
        messages.push({ role: rec.role, content: rec.content });
      }
    }
    if (userInput.trim()) messages.push({ role: 'user', content: userInput });
  }

  const normalizedInjects: NormalizedInject[] = [];
  for (const inj of Array.isArray(a.injects) ? a.injects : []) {
    if (!inj || typeof inj !== 'object') continue;
    const rec = inj as Record<string, unknown>;
    if (typeof rec.content !== 'string') continue;
    normalizedInjects.push({
      role: normRole(rec.role),
      content: rec.content,
      position: typeof rec.position === 'string' && rec.position ? rec.position : 'in_chat',
      depth: typeof rec.depth === 'number' && Number.isFinite(rec.depth) ? Math.max(0, Math.trunc(rec.depth)) : 0,
      order: typeof rec.order === 'number' && Number.isFinite(rec.order) ? Math.trunc(rec.order) : 100,
      ...(typeof rec.should_scan === 'boolean' ? { should_scan: rec.should_scan } : {}),
    });
  }
  if (ctx.mode === 'generate') {
    for (const p of getActiveInjectedPromptsPayload()) {
      normalizedInjects.push({
        role: normRole(p.role),
        content: p.content,
        position: p.position ?? 'in_chat',
        depth: p.depth ?? 0,
        order: p.order ?? 100,
        ...(p.should_scan ? { should_scan: true } : {}),
      });
    }
  }
  if (normalizedInjects.length > 0) messages = applyInjectsToMessages(messages, normalizedInjects);

  const ca = (a.custom_api && typeof a.custom_api === 'object' ? a.custom_api : {}) as Record<string, unknown>;
  const temp = numOrUndef(a.temperature ?? ca.temperature);
  const topP = numOrUndef(a.top_p ?? ca.top_p);
  const maxTok = numOrUndef(a.max_tokens ?? ca.max_tokens);

  const body: Record<string, unknown> = {
    messages,
    ...(ctx.characterId ? { character_id: ctx.characterId } : {}),
    ...(orderedPrompts ? { ordered_prompts: orderedPrompts } : {}),
    ...(normalizedInjects.length > 0 ? { injects: normalizedInjects } : {}),
    ...(maxChatHistory !== undefined ? { max_chat_history: maxChatHistory } : {}),
    ...(shouldStream ? { should_stream: true } : {}),
    ...(temp !== undefined ? { temperature: temp } : {}),
    ...(topP !== undefined ? { top_p: topP } : {}),
    ...(maxTok !== undefined ? { max_tokens: maxTok } : {}),
  };

  return { generationId, shouldStream, body };
}

/** 执行流式/非流式 generate / generateRaw，并派发精确 JSR iframe_events 生命周期事件 */
export async function runTavernGenerate(
  rawArgs: unknown,
  ctx: TavernGenerateHostContext,
): Promise<TavernGenerateResult> {
  const { generationId, shouldStream, body } = buildGenerateRawPayload(rawArgs, ctx);
  if ((body.messages as unknown[]).length === 0) throw new Error('消息列表为空');
  if (activeGenerations.has(generationId)) throw new Error(`生成 ID '${generationId}' 正在进行中`);

  const controller = new AbortController();
  activeGenerations.set(generationId, controller);
  emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.GENERATION_REQUESTED, generationId, ctx.mode ?? 'generateRaw', {
    should_stream: shouldStream,
  });
  emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.GENERATION_STARTED, generationId);

  try {
    const res = await authorizedFetch(`${BASE}/chat/generate-raw`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      signal: controller.signal,
    });
    const ct = res.headers?.get?.('content-type')?.toLowerCase() ?? '';
    let finalText = '';
    let injected: string[] = [];

    if (shouldStream && ct.includes('text/event-stream') && res.body) {
      let acc = '';
      let streamErr: string | null = null;
      await pumpSseFrames(res, (data) => {
        const t = data.trim();
        if (!t || t === '[DONE]') return;
        let p: Record<string, unknown>;
        try {
          p = JSON.parse(t) as Record<string, unknown>;
        } catch {
          return;
        }
        if (typeof p.error === 'string' && p.error) {
          streamErr = p.error;
          return;
        }
        const ch = (p.choices as Array<{ delta?: { content?: unknown } }> | undefined)?.[0]?.delta?.content;
        const delta = typeof p.delta === 'string' ? p.delta : typeof ch === 'string' ? ch : '';
        if (delta) {
          acc += delta;
          emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_FULLY, acc, generationId);
          emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_INCREMENTALLY, delta, generationId);
        }
        if (p.done === true && typeof p.text === 'string' && p.text.length >= acc.length) acc = p.text;
        if (Array.isArray(p.injected)) injected = p.injected.map(String);
      });
      if (streamErr) throw new Error(streamErr);
      finalText = acc;
    } else {
      const data = (await res.json().catch(() => ({}))) as {
        ok?: boolean;
        text?: string;
        error?: string;
        injected?: string[];
      };
      if (!res.ok || data.ok === false || typeof data.text !== 'string') {
        throw new Error(data.error ?? `HTTP ${res.status}`);
      }
      finalText = data.text;
      injected = Array.isArray(data.injected) ? data.injected : [];
      if (shouldStream && finalText) {
        emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_FULLY, finalText, generationId);
        emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_INCREMENTALLY, finalText, generationId);
      }
    }

    emitGenEvent(ctx.runtimeHub, IFRAME_EVENTS.GENERATION_ENDED, finalText, generationId);
    pruneOnceInjectedPrompts();
    return { text: finalText, injected, generationId };
  } finally {
    activeGenerations.delete(generationId);
  }
}

// ---- Tavern Regex 宿主写入 ----
export interface HostRegexOpsContext {
  runtimeHub?: TavernRuntimeHub;
  requireHighPrivilege?: boolean;
  onSaveGlobalRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  onSaveCharacterRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  onSavePresetRegex?: (scripts: RegexScript[]) => Promise<void> | void;
}

export async function replaceTavernRegexesHost(
  regexes: TavernRegex[],
  option: Record<string, unknown> | undefined,
  ctx: HostRegexOpsContext,
): Promise<{ ok: boolean; error?: string }> {
  if (ctx.requireHighPrivilege !== false && !isHighPrivilegeScriptsEnabled()) {
    return { ok: false, error: '未开启高权限脚本写入，已拒绝修改正则' };
  }
  const list = Array.isArray(regexes) ? regexes : [];
  const scope = String(option?.type ?? option?.scope ?? 'all');
  const saveScope = async (sc: TavernRegexScope, items: TavernRegex[]) => {
    const conv = items.map(fromTavernRegex);
    if (sc === 'global') await (ctx.onSaveGlobalRegex ? ctx.onSaveGlobalRegex(conv) : saveRegexScripts(conv));
    else if (sc === 'preset') await ctx.onSavePresetRegex?.(conv);
    else await ctx.onSaveCharacterRegex?.(conv);
    ctx.runtimeHub?.setScopedRegexes(sc, items.map((r) => ({ ...r, scope: sc })));
  };

  if (scope === 'global' || scope === 'preset' || scope === 'character') {
    await saveScope(scope, list);
  } else {
    const g = list.filter((r) => r.scope === 'global');
    const p = list.filter((r) => r.scope === 'preset');
    const c = list.filter((r) => !r.scope || r.scope === 'character');
    if (g.length > 0) await saveScope('global', g);
    if (p.length > 0) await saveScope('preset', p);
    await saveScope('character', c);
  }
  return { ok: true };
}

// ---- Preset 宿主存储桥 ----
function asFields(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

export async function replacePresetHost(
  name: string,
  preset: TavernPresetSnapshot,
  hub?: TavernRuntimeHub,
  onPresetChanged?: () => Promise<void> | void,
  characterId?: string | null,
): Promise<{ ok: boolean; error?: string }> {
  const key = name || 'in_use';
  try {
    const listed = await listPresets();
    const targetId =
      key === 'in_use' ? listed.character_bindings?.[characterId ?? ''] ?? listed.active_id : listed.presets.find((p) => p.name === key || p.id === key)?.id ?? null;
    if (!targetId) return { ok: false, error: '未找到可写入的预设库条目' };
    if (preset && typeof preset === 'object') {
      const target = listed.presets.find(item => item.id === targetId)?.name || targetId;
      if (!await askConfirm({
        title: '脚本请求修改预设',
        message: '角色卡或扩展脚本要覆盖「' + target + '」的提示词和设置。取消将保留原文。',
        confirmText: '允许本次修改',
        danger: true,
      })) return { ok: false, error: '已取消修改预设' };
      const s = preset.settings;
      const prompts = preset.prompts ?? [];
      // 运行时只收到脚本目录，不含正文、图标和正则。先按目标编号取原件，
      // 绝不能用目录覆盖脚本树，也不能从另一个活动预设补齐缺失字段。
      const original = preset.extensions ? (await getPreset(targetId)).document : undefined;
      const raw = original?.raw_extra ?? {};
      const ext = asFields(raw.extensions);
      const saved = asFields(ext.tavern_helper);
      const patch = asFields(preset.extensions?.tavern_helper);
      const merged = { ...ext, ...preset.extensions };
      if (ext.tavern_helper && preset.extensions?.tavern_helper) {
        merged.tavern_helper = {
          ...saved, ...patch,
          ...(saved.scripts !== undefined ? { scripts: saved.scripts } : {}),
        };
      }
      const doc: StPresetDocument = {
        name: preset.name || key,
        prompts: prompts.map((p, idx) => {
          const pos = p.position as { type?: string; depth?: number; order?: number } | undefined;
          const id = String(p.id ?? p.identifier ?? `p_${idx}`);
          return {
            identifier: id,
            name: String(p.name ?? `prompt_${idx}`),
            role: normRole(p.role),
            content: String(p.content ?? ''),
            system_prompt: ['main', 'nsfw', 'jailbreak', 'enhanceDefinitions'].includes(id),
            marker: p.content === undefined,
            enabled: p.enabled !== false,
            injection_position: pos?.type === 'in_chat' ? 1 : 0,
            injection_depth: Number(pos?.depth ?? 4),
            injection_order: Number(pos?.order ?? 100),
            forbid_overrides: false,
          };
        }),
        prompt_order: prompts.map((p, idx) => ({ identifier: String(p.id ?? p.identifier ?? `p_${idx}`), enabled: p.enabled !== false })),
        sampling: {
          temperature: numOrNull(s?.temperature),
          top_p: numOrNull(s?.top_p),
          top_k: numOrNull(s?.top_k),
          min_p: numOrNull(s?.min_p),
          frequency_penalty: numOrNull(s?.frequency_penalty),
          presence_penalty: numOrNull(s?.presence_penalty),
          repetition_penalty: numOrNull(s?.repetition_penalty),
          openai_max_tokens: numOrNull(s?.max_completion_tokens),
          openai_max_context: numOrNull(s?.max_context),
          squash_system_messages: Boolean(s?.squash_system_messages),
        },
        ...(preset.extensions ? { raw_extra: { ...raw, extensions: merged } } : {}),
      };
      await updatePreset(targetId, { document: doc });
      hub?.upsertPreset(key, preset);
      await onPresetChanged?.();
    }
  } catch {
    return { ok: false, error: '预设保存失败，请重新加载后重试' };
  }
  return { ok: true };
}

export async function loadPresetHost(
  name: string,
  hub?: TavernRuntimeHub,
  onPresetChanged?: () => Promise<void> | void,
): Promise<{ ok: boolean; loaded: boolean }> {
  if (!name || name === 'in_use') return { ok: true, loaded: false };
  try {
    const listed = await listPresets();
    const hit = listed.presets.find((p) => p.name === name || p.id === name);
    if (!hit) return { ok: false, loaded: false };
    if (listed.active_id !== hit.id) {
      if (!await askConfirm({
        title: '脚本请求切换全局预设',
        message: '切换到「' + hit.name + '」会影响所有跟随全局预设的角色。',
        confirmText: '允许本次切换',
      })) return { ok: false, loaded: false };
      await activatePreset(hit.id);
    }
    hub?.selectPreset(hit.name);
    await onPresetChanged?.();
    return { ok: true, loaded: true };
  } catch {
    return { ok: false, loaded: false };
  }
}

// ---- 聊天绑定世界书与世界书条目 CRUD ----
const chatWbKey = (name: string) => libraryScopedKey(`kedai.chat-wb.v1.${name}`);

function readChatWbEntries(name: string): WorldBookEntry[] {
  const value = localStorage.getItem(chatWbKey(name));
  if (value === null) return [];
  const parsed: unknown = JSON.parse(value);
  if (!Array.isArray(parsed)) throw new Error('会话世界书格式异常，已停止写入');
  return parsed as WorldBookEntry[];
}

function writeChatWbEntries(name: string, entries: WorldBookEntry[]): void {
  // 配额不足或存储不可用时让 RPC 返回错误，不能广播一份并未写入的世界书。
  localStorage.setItem(chatWbKey(name), JSON.stringify(entries));
}

function buildWorldEntry(id: number, p: ReturnType<typeof fromV3OrV2WorldbookPatch>): WorldBookEntry {
  return {
    id,
    comment: p.comment ?? '',
    content: p.content ?? '',
    keys: p.keys ?? [],
    keys_secondary: p.keys_secondary ?? [],
    enabled: p.enabled !== false,
    constant: p.constant === true,
    position: p.position ?? 0,
    depth: p.depth ?? 4,
    order: p.order ?? 100,
    ...(typeof p.probability === 'number' ? { probability: p.probability } : {}),
  };
}

export function toHelperWorldEntry(e: WorldBookEntry): Record<string, unknown> {
  const keys = Array.isArray(e.keys) ? e.keys : [];
  const keysSecondary = Array.isArray(e.keys_secondary) ? e.keys_secondary : [];
  const v3 = toV3WorldbookEntry({ ...e, uid: e.id, keys, keys_secondary: keysSecondary }, e.id);
  return {
    uid: e.id,
    name: v3.name,
    comment: e.comment ?? '',
    enabled: e.enabled !== false,
    content: e.content ?? '',
    key: keys,
    keys,
    keysecondary: keysSecondary,
    keys_secondary: keysSecondary,
    constant: e.constant === true,
    position: e.position ?? 0,
    depth: e.depth ?? 0,
    order: e.order ?? 100,
    probability: e.probability ?? null,
    strategy: v3.strategy,
    recursion: v3.recursion,
    effect: v3.effect,
  };
}

export async function applyCharacterWorldbookSet(
  characterId: string,
  lorebookName: string,
  list: unknown[],
  highPrivilege: boolean,
): Promise<{ updated: number; entries: Array<Record<string, unknown>> }> {
  const patches = new Map<number, ReturnType<typeof fromV3OrV2WorldbookPatch>>();
  for (const item of list) {
    if (!item || typeof item !== 'object') continue;
    const parsed = fromV3OrV2WorldbookPatch(item as Record<string, unknown>);
    if (parsed.uid === undefined) continue;
    if (!highPrivilege && typeof parsed.enabled !== 'boolean') continue;
    patches.set(parsed.uid, parsed);
  }
  const current = await getCharacterWorldEntries(characterId);
  let updated = 0;
  const next = current.map((e) => {
    const patch = patches.get(e.id);
    if (!patch) return e;
    if (!highPrivilege) {
      const state = Boolean(patch.enabled);
      if ((e.enabled !== false) === state) return e;
      updated += 1;
      return { ...e, enabled: state };
    }
    const merged: WorldBookEntry = { ...e };
    let changed = false;
    const upd: Partial<WorldBookEntry> = {};
    if (typeof patch.enabled === 'boolean' && (e.enabled !== false) !== patch.enabled) upd.enabled = patch.enabled;
    if (typeof patch.comment === 'string' && patch.comment !== (e.comment ?? '')) upd.comment = patch.comment;
    if (typeof patch.content === 'string' && patch.content !== (e.content ?? '')) upd.content = patch.content;
    if (Array.isArray(patch.keys)) upd.keys = patch.keys;
    if (Array.isArray(patch.keys_secondary)) upd.keys_secondary = patch.keys_secondary;
    if (typeof patch.constant === 'boolean' && (e.constant === true) !== patch.constant) upd.constant = patch.constant;
    for (const k of ['position', 'depth', 'order'] as const) {
      if (Number.isInteger(patch[k])) upd[k] = patch[k];
    }
    if (typeof patch.probability === 'number' && Number.isFinite(patch.probability)) upd.probability = patch.probability;
    if (Object.keys(upd).length > 0) {
      Object.assign(merged, upd);
      changed = true;
    }
    if (changed) updated += 1;
    return merged;
  });
  const saved = updated > 0 ? await saveCharacterWorldEntries(characterId, next) : current;
  const entries = saved.map(toHelperWorldEntry);
  if (updated > 0) broadcastCardEvent('worldinfo_updated', lorebookName, { entries });
  return { updated, entries };
}

// 角色卡脚本与资源帧有各自的运行时。仅合并经过授权且仍在途的相同操作，
// 完成后立即释放，后续主动新增相同内容仍然有效。
const writingWorldbooks = new Map<string, Promise<unknown>>();
async function shareWorldbookWrite<T>(identity: unknown[], write: () => Promise<T>): Promise<T> {
  const key = JSON.stringify(identity);
  const pending = writingWorldbooks.get(key);
  if (pending) return pending as Promise<T>;
  const task = write();
  writingWorldbooks.set(key, task);
  try {
    return await task;
  } finally {
    writingWorldbooks.delete(key);
  }
}

// 与后端 world_book::parse_decorators 的编辑视图对齐，仅用于校验回执，不改提交原文。
function visibleWorldbookContent(text: string): string {
  if (!text.startsWith('@@')) return text;
  const lines = text.split('\n');
  const visible: string[] = [];
  let i = 0;
  while (i < lines.length && lines[i].startsWith('@@')) {
    if (lines[i].startsWith('@@@')) visible.push(lines[i].slice(1).trimEnd());
    i++;
  }
  return visible.concat(lines.slice(i)).join('\n');
}

export async function applyCharacterWorldbookCreate(
  characterId: string,
  lorebookName: string,
  list: unknown[],
): Promise<{ created: number; created_ids: number[]; entries: Array<Record<string, unknown>> }> {
  // 后端不会显示既无正文又无触发词的条目，提前跳过，避免重试时遗留隐藏行。
  const drafts = list
    .filter((r): r is Record<string, unknown> => Boolean(r && typeof r === 'object' && !Array.isArray(r)))
    .map((r) => buildWorldEntry(0, fromV3OrV2WorldbookPatch(r)))
    .filter(e => e.keys.some(Boolean) || visibleWorldbookContent(e.content));
  return shareWorldbookWrite(['create', characterId, lorebookName, drafts], async () => {
    const current = await getCharacterWorldEntries(characterId);
    let nextId = current.reduce((m, e) => Math.max(m, e.id ?? 0), -1) + 1;
    const added = drafts.map(e => ({ ...e, id: nextId++ }));
    // PUT 是增量叠加。仅提交新增行，并用 added 让服务端在写锁内分配实际 UID。
    const saved = added.length > 0
      ? await saveCharacterWorldEntries(characterId, added, [], added.map(e => e.id))
      : current;
    const oldIds = new Set(current.map(e => e.id));
    const candidates = saved.filter(e => !oldIds.has(e.id)).sort((a, b) => b.id - a.id);
    const createdIds: number[] = [];
    for (const draft of added) {
      const visible = visibleWorldbookContent(draft.content);
      const i = candidates.findIndex(e => e.comment === draft.comment && e.content === visible);
      if (i >= 0) createdIds.push(candidates.splice(i, 1)[0].id);
    }
    const entries = saved.map(toHelperWorldEntry);
    if (createdIds.length) broadcastCardEvent('worldinfo_updated', lorebookName, { entries });
    return { created: createdIds.length, created_ids: createdIds, entries };
  });
}

export function getOrCreateChatWorldbookHost(
  preferredName: string | undefined,
  sessionId: string | null | undefined,
  hub?: TavernRuntimeHub,
): string {
  const existing = hub?.getChatWorldbookName();
  if (existing) return existing;
  const clean = typeof preferredName === 'string' && preferredName.trim()
    ? preferredName.trim()
    : `chat_${sessionId || 'default'}`;
  if (readChatWbEntries(clean).length === 0) writeChatWbEntries(clean, []);
  hub?.setChatWorldbookName(clean);
  return clean;
}

export async function readWorldbookEntriesHost(
  name: string,
  characterId: string | null | undefined,
  primaryName: string | null | undefined,
  hub?: TavernRuntimeHub,
): Promise<Array<Record<string, unknown>> | null> {
  if (hub?.getChatWorldbookName() === name) return readChatWbEntries(name).map(toHelperWorldEntry);
  if (characterId && primaryName && name === primaryName) {
    return (await getCharacterWorldEntries(characterId)).map(toHelperWorldEntry);
  }
  return null;
}

export async function deleteWorldbookEntriesHost(
  name: string,
  uids: number[],
  characterId: string | null | undefined,
  primaryName: string | null | undefined,
  hub?: TavernRuntimeHub,
): Promise<{ ok: boolean; deleted: number; entries: Array<Record<string, unknown>>; reason?: string }> {
  const uidSet = new Set(uids.filter((n) => Number.isInteger(n)));
  if (hub?.getChatWorldbookName() === name) {
    const cur = readChatWbEntries(name);
    const kept = cur.filter((e) => !uidSet.has(e.id));
    if (kept.length !== cur.length) writeChatWbEntries(name, kept);
    const entries = kept.map(toHelperWorldEntry);
    if (kept.length !== cur.length) broadcastCardEvent('worldinfo_updated', name, { entries });
    return { ok: true, deleted: cur.length - kept.length, entries };
  }
  if (!isHighPrivilegeScriptsEnabled()) {
    return { ok: false, deleted: 0, entries: [], reason: '未开启高权限脚本写入，已拒绝删除世界书条目' };
  }
  if (!characterId || !primaryName || name !== primaryName) return { ok: false, deleted: 0, entries: [] };
  return shareWorldbookWrite(['delete', characterId, name, [...uidSet].sort((a, b) => a - b)], async () => {
    const cur = await getCharacterWorldEntries(characterId);
    const removed = cur.filter(e => uidSet.has(e.id)).map(e => e.id);
    const saved = removed.length ? await saveCharacterWorldEntries(characterId, [], removed) : cur;
    const remaining = new Set(saved.map(e => e.id));
    const deleted = removed.filter(id => !remaining.has(id)).length;
    const entries = saved.map(toHelperWorldEntry);
    if (deleted) broadcastCardEvent('worldinfo_updated', name, { entries });
    return { ok: true, deleted, entries };
  });
}

export function upsertChatWorldbookEntriesHost(
  name: string,
  list: unknown[],
  mode: 'set' | 'create',
): { updated: number; created: number; entries: Array<Record<string, unknown>> } {
  const cur = readChatWbEntries(name);
  const objs = list.filter((x): x is Record<string, unknown> => Boolean(x && typeof x === 'object' && !Array.isArray(x)));
  let next: WorldBookEntry[];
  let updated = 0;
  let created = 0;
  if (mode === 'create') {
    let nextId = cur.reduce((m, e) => Math.max(m, e.id ?? 0), -1) + 1;
    next = [...cur, ...objs.map((r) => buildWorldEntry(nextId++, fromV3OrV2WorldbookPatch(r)))];
    created = objs.length;
  } else {
    next = objs.map((r, idx) => {
      const p = fromV3OrV2WorldbookPatch(r);
      return buildWorldEntry(p.uid ?? idx, p);
    });
    updated = objs.length;
  }
  writeChatWbEntries(name, next);
  const entries = next.map(toHelperWorldEntry);
  broadcastCardEvent('worldinfo_updated', name, { entries });
  return { updated, created, entries };
}

export async function dispatchWorldbookRpc(
  op: 'lorebook-entries' | 'lorebook-set' | 'lorebook-create' | 'lorebook-delete',
  wbName: string,
  payload: unknown,
  ctx: { characterId?: string | null; primaryName?: string | null; runtimeHub?: TavernRuntimeHub },
): Promise<unknown> {
  if (op === 'lorebook-entries') {
    return readWorldbookEntriesHost(wbName, ctx.characterId, ctx.primaryName, ctx.runtimeHub);
  }
  if (op === 'lorebook-delete') {
    const ids = (Array.isArray(payload) ? payload : [payload]).map(Number).filter(Number.isInteger);
    return deleteWorldbookEntriesHost(wbName, ids, ctx.characterId, ctx.primaryName, ctx.runtimeHub);
  }
  const list = Array.isArray(payload) ? payload : [];
  if (ctx.runtimeHub?.getChatWorldbookName() === wbName) {
    return upsertChatWorldbookEntriesHost(wbName, list, op === 'lorebook-create' ? 'create' : 'set');
  }
  if (op === 'lorebook-create' && !isHighPrivilegeScriptsEnabled()) {
    return { ok: false, created: 0, reason: '未开启高权限脚本写入，已拒绝创建世界书条目' };
  }
  if (!ctx.characterId || !ctx.primaryName || wbName !== ctx.primaryName) {
    return op === 'lorebook-create' ? { ok: false, created: 0, entries: [] } : false;
  }
  return op === 'lorebook-create'
    ? applyCharacterWorldbookCreate(ctx.characterId, wbName, list)
    : applyCharacterWorldbookSet(ctx.characterId, wbName, list, isHighPrivilegeScriptsEnabled());
}
