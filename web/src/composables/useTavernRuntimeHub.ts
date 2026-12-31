import { libraryScopedKey } from '../libraryScope';
// useTavernRuntimeHub.ts — 统一三运行时（sandbox / resource-frame / render-frame）宿主中枢（L2）。
// 职责：
//  1. 维护当前聊天下全部存活 iframe 的注册表（按 channel::nonce 索引，卸载自动清理）；
//  2. 从 Pinia store 同步组装 TavernRuntimeSnapshot，并在消息/MVU/生成态/世界书变化时推送 sync-delta；
//  3. 跨 iframe 中继 cross-event（变长 args，含防回声与重入上限）与 global-init（initializeGlobal）；
//  4. 接收 L1 sandboxBroadcast 发出的宿主生命周期 tavern_events 并广播给全量框架；
//  5. 安全处理 host-style / host-chat-attr / vars-sync / tavern-slash 上行消息。
import { getCurrentInstance, onBeforeUnmount, watch, type Ref } from 'vue';
import type {
  AudioChannelSettings,
  AudioChannelType,
  CharacterRecord,
  RegexScript,
  StPresetDocument,
  WorldBookRecord,
} from '../api/types';
import { getAudioController } from '../audioController';
import { unwrapStatTree } from '../mvu/unwrap';
import {
  applyHostChatDataAttr,
  cleanupHostStyleBridge,
  upsertHostScopedStyle,
} from '../utils/hostStyleBridge';
import { registerRuntimeHubListener } from '../utils/sandboxBroadcast';
import {
  clearOwnerInjectedPrompts,
  injectHostPrompts,
  uninjectHostPrompts,
} from '../utils/tavernInjectedPrompts';
import {
  clearOwnerMacroLikes,
  registerHostMacroLike,
  toTavernRegex,
  unregisterHostMacroLike,
} from '../utils/tavernMacroLike';
import type {
  CharWorldbooks,
  SlashExecResult,
  SnapshotChatMessage,
  TavernAudioSnapshot,
  TavernPresetSnapshot,
  TavernRegex,
  TavernRegexScope,
  TavernRuntimeDelta,
  TavernRuntimeSnapshot,
} from '../utils/tavernRuntimeTypes';
import { characterGreetingsOf, sanitizePlaneObject, type MvuVarsSnapshot } from './resourceFrameUtils';

export type HubFrameKind = 'sandbox' | 'resource-frame' | 'render-frame';

export interface RegisteredHubFrame {
  win: { postMessage(message: unknown, targetOrigin: string): void };
  nonce: string;
  channel: string;
  kind: HubFrameKind;
  frame?: HTMLIFrameElement;
  messageId?: number;
}

type ScriptPreset = StPresetDocument & { libraryId?: string };

export interface TavernRuntimeHubOptions {
  scrollArea?: Ref<HTMLElement | null>;
  sessionId?: Ref<string | null>;
  currentCharacter?: Ref<CharacterRecord | null>;
  currentCharacterId?: Ref<string | null>;
  userName?: Ref<string>;
  userAvatarPath?: Ref<string>;
  messages?: Ref<Array<{ id?: string | number; role: string; content: string; extra?: Record<string, unknown> }>>;
  mvuVariables?: Ref<MvuVarsSnapshot | null>;
  generating?: Ref<boolean>;
  worldBooks?: Ref<WorldBookRecord[]>;
  presetName?: Ref<string>;
  presetNames?: Ref<string[]>;
  activePreset?: Ref<ScriptPreset | null | undefined>;
  modelName?: Ref<string>;
  globalRegexScripts?: Ref<RegexScript[]>;
  presetRegexScripts?: Ref<RegexScript[]>;
  characterRegexEnabled?: Ref<boolean>;
  executeSlash?: (command: string, stillHere: () => boolean) => Promise<SlashExecResult>;
  onMvuReplace?: (data: { stat_data?: unknown; display_data?: unknown }) => void;
  onRefreshMessage?: (messageId: number) => void;
}

const MAX_RELAY_DEPTH = 8;

function safePlain<T>(value: T): T {
  if (value === null || value === undefined || typeof value !== 'object') return value;
  try {
    return JSON.parse(JSON.stringify(value)) as T;
  } catch {
    return (Array.isArray(value) ? [] : {}) as T;
  }
}

function cardGlobalsKey(characterId: string): string {
  return libraryScopedKey(`kedai.card-globals.${characterId}`);
}

function readStoredGlobals(characterId: string): Record<string, unknown> {
  if (!characterId) return {};
  try {
    const raw = localStorage.getItem(cardGlobalsKey(characterId));
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

function writeStoredGlobals(characterId: string, obj: Record<string, unknown>): void {
  if (!characterId) return;
  try {
    localStorage.setItem(cardGlobalsKey(characterId), JSON.stringify(obj));
  } catch {
    /* 忽略配额错误 */
  }
}

function readAudioSnapshot(): TavernAudioSnapshot {
  const c = getAudioController();
  const mk = (t: AudioChannelType) =>
    c
      ? { l: c.getAudioList(t), s: c.getAudioSettings(t), u: c.getCurrentAudio(t) }
      : { l: [], s: { enabled: true, mode: t === 'bgm' ? 'repeat_all' : 'play_one_and_stop', muted: false, volume: 50 }, u: { src: '', title: '', playing: false, progress: 0 } };
  const b = mk('bgm');
  const a = mk('ambient');
  return { list: { bgm: b.l, ambient: a.l }, settings: { bgm: b.s, ambient: a.s }, current: { bgm: b.u, ambient: a.u } };
}

function applyHubAudioOp(op: string, args: unknown[]): void {
  const c = getAudioController();
  if (!c) return;
  const type = (args[0] === 'ambient' ? 'ambient' : 'bgm') as AudioChannelType;
  const v = args[1];
  if (op === 'playAudio') {
    const a = v && typeof v === 'object' ? (v as { title?: unknown; url?: unknown }) : undefined;
    c.playAudio(type, a && typeof a.url === 'string' ? { title: typeof a.title === 'string' ? a.title : undefined, url: a.url } : undefined);
  } else if (op === 'pauseAudio') c.pauseAudio(type);
  else if (op === 'replaceAudioList' || op === 'appendAudioList') {
    c[op](type, Array.isArray(v) ? (v as Array<{ title?: string; url: string }>) : []);
  } else if (op === 'setAudioSettings') {
    c.setAudioSettings(type, (v && typeof v === 'object' ? v : {}) as Partial<AudioChannelSettings>);
  }
}

function slimPresetExtensions(rawExt: unknown): Record<string, unknown> {
  if (!rawExt || typeof rawExt !== 'object' || Array.isArray(rawExt)) {
    return { tavern_helper: { scripts: [], variables: {} } };
  }
  const src = rawExt as Record<string, unknown>;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(src)) {
    // regex_scripts 与 SPreset.RegexBinding 已由 snap.regexes 单独承载，避免在 boot 快照里重复拷贝数百 KB
    if (k === 'regex_scripts' || k === 'SPreset') continue;
    if (k === 'tavern_helper' && v && typeof v === 'object' && !Array.isArray(v)) {
      const th = v as Record<string, unknown>;
      const rawScripts = Array.isArray(th.scripts) ? th.scripts : [];
      const stubScripts = rawScripts.map((item) => {
        if (!item || typeof item !== 'object' || Array.isArray(item)) return item;
        const rec = item as Record<string, unknown>;
        return {
          id: rec.id,
          name: rec.name,
          type: rec.type,
          enabled: rec.enabled,
        };
      });
      out.tavern_helper = {
        ...safePlain(th),
        scripts: stubScripts,
      };
      continue;
    }
    out[k] = safePlain(v);
  }
  if (!out.tavern_helper) {
    out.tavern_helper = { scripts: [], variables: {} };
  }
  return out;
}

function presetDocToSnapshot(doc: ScriptPreset | null | undefined, fallbackName: string): TavernPresetSnapshot {
  const s = doc?.sampling;
  return {
    libraryId: doc?.libraryId,
    prompt_order: doc?.prompt_order?.map(({ identifier, enabled }) => ({ identifier, enabled })),
    name: doc?.name || fallbackName || 'default',
    settings: {
      max_context: s?.openai_max_context ?? 200000,
      max_completion_tokens: s?.openai_max_tokens ?? 2048,
      reply_count: 1,
      should_stream: false,
      temperature: s?.temperature ?? 1,
      frequency_penalty: s?.frequency_penalty ?? 0,
      presence_penalty: s?.presence_penalty ?? 0,
      repetition_penalty: s?.repetition_penalty ?? 1,
      top_p: s?.top_p ?? 1,
      min_p: s?.min_p ?? 0,
      top_k: s?.top_k ?? 0,
      top_a: 0,
      seed: -1,
      squash_system_messages: Boolean(s?.squash_system_messages),
    },
    prompts: (doc?.prompts ?? []).map((p) => ({
      id: p.identifier,
      name: p.name,
      marker: p.marker,
      system_prompt: p.system_prompt,
      enabled: p.enabled !== false,
      position: p.injection_position === 1
        ? { type: 'in_chat', depth: p.injection_depth ?? 4, order: p.injection_order ?? 100 }
        : { type: 'relative' },
      role: p.role ?? 'system',
      ...(p.marker ? {} : { content: p.content ?? '' }),
      ...(p.extra ? { extra: safePlain(p.extra) } : {}),
    })),
    prompts_unused: [],
    extensions: slimPresetExtensions(doc?.raw_extra?.extensions),
  };
}

export function useTavernRuntimeHub(opts: TavernRuntimeHubOptions = {}) {
  const frames = new Map<string, RegisteredHubFrame>();
  const sharedGlobals: Record<string, unknown> = {};
  const sharedGlobalOwners = new Map<string, string>();
  const scopeVars: TavernRuntimeSnapshot['variables'] = {
    global: {},
    preset: {},
    character: {},
    chat: {},
    script: {},
    extension: {},
  };
  const regexOverrides: Partial<Record<TavernRegexScope, TavernRegex[] | null>> = {};
  const presetStore = new Map<string, TavernPresetSnapshot>();
  let activePresetNameOverride: string | null = null;
  let chatWorldbookName: string | null = null;
  let relayDepth = 0;
  let disposed = false;

  const keyOf = (channel: string, nonce: string): string => `${channel}::${nonce}`;

  function cleanupFrameOwnership(key: string): void {
    clearOwnerInjectedPrompts(key);
    clearOwnerMacroLikes(key);
    for (const [gName, owner] of sharedGlobalOwners) {
      if (owner === key) {
        sharedGlobalOwners.delete(gName);
        delete sharedGlobals[gName];
      }
    }
  }

  function pruneDisconnected(): void {
    for (const [k, rec] of frames) {
      if (rec.frame && !rec.frame.isConnected) {
        frames.delete(k);
        cleanupFrameOwnership(k);
      }
    }
  }

  function registerFrame(rec: RegisteredHubFrame): () => void {
    const key = keyOf(rec.channel, rec.nonce);
    if (disposed) return () => {};
    if (frames.has(key)) cleanupFrameOwnership(key);
    const registration = { ...rec };
    frames.set(key, registration);
    return () => {
      if (frames.get(key) === registration) {
        frames.delete(key);
        cleanupFrameOwnership(key);
      }
    };
  }

  function unregisterFrame(channel: string, nonce: string): void {
    const key = keyOf(channel, nonce);
    frames.delete(key);
    cleanupFrameOwnership(key);
  }

  function unregisterByWindow(win: unknown): void {
    for (const [k, rec] of frames) {
      if (rec.win === win) {
        frames.delete(k);
        cleanupFrameOwnership(k);
      }
    }
  }

  function buildSnapshotMessages(): SnapshotChatMessage[] {
    const list = opts.messages?.value ?? [];
    const ch = opts.currentCharacter?.value ?? null;
    const charName = ch?.chara_name || ch?.name || '';
    const uName = opts.userName?.value?.trim() || '用户';
    const greetings = characterGreetingsOf(ch);
    const mvuRaw = opts.mvuVariables?.value;
    const mvuPlain = mvuRaw
      ? {
          stat_data: sanitizePlaneObject(unwrapStatTree(mvuRaw.stat_data ?? {})),
          display_data: sanitizePlaneObject(unwrapStatTree(mvuRaw.display_data ?? mvuRaw.stat_data ?? {})),
          delta_data: sanitizePlaneObject(mvuRaw.delta_data ?? {}),
          schema: sanitizePlaneObject(mvuRaw.schema ?? { type: 'object', properties: {} }),
          initialized_lorebooks: sanitizePlaneObject(mvuRaw.initialized_lorebooks ?? {}),
        }
      : { stat_data: {}, display_data: {}, delta_data: {}, schema: { type: 'object', properties: {} }, initialized_lorebooks: {} };

    return list.map((msg, idx) => {
      const role: 'system' | 'assistant' | 'user' =
        msg.role === 'user' ? 'user' : msg.role === 'system' ? 'system' : 'assistant';
      const extra = msg.extra && typeof msg.extra === 'object' ? sanitizePlaneObject(msg.extra) : {};
      const rawSwipes = Array.isArray(extra.swipes) ? extra.swipes : [];
      const extractedSwipes = rawSwipes.map((s) => {
        if (s && typeof s === 'object' && typeof (s as { content?: unknown }).content === 'string') {
          return (s as { content: string }).content;
        }
        return typeof s === 'string' ? s : '';
      });
      const isGreetingFloor = idx === 0 && role === 'assistant' && greetings.length > 0 && extractedSwipes.length === 0;
      const swipes = isGreetingFloor
        ? greetings.slice()
        : extractedSwipes.length > 0
          ? extractedSwipes
          : [String(msg.content ?? '')];
      const matchedGreeting = isGreetingFloor ? greetings.findIndex((g) => g === msg.content) : -1;
      const rawSwipeId = typeof extra.swipe_id === 'number' && Number.isInteger(extra.swipe_id) ? extra.swipe_id : 0;
      const swipeId = isGreetingFloor
        ? Math.max(0, matchedGreeting)
        : rawSwipeId >= 0 && rawSwipeId < swipes.length
          ? rawSwipeId
          : 0;
      const msgMvuRaw = (extra.mvu as MvuVarsSnapshot | undefined) ?? null;
      const msgData: Record<string, unknown> = msgMvuRaw
        ? {
            stat_data: sanitizePlaneObject(unwrapStatTree(msgMvuRaw.stat_data ?? {})),
            display_data: sanitizePlaneObject(unwrapStatTree(msgMvuRaw.display_data ?? msgMvuRaw.stat_data ?? {})),
            delta_data: sanitizePlaneObject(msgMvuRaw.delta_data ?? {}),
            schema: sanitizePlaneObject(msgMvuRaw.schema ?? { type: 'object', properties: {} }),
            initialized_lorebooks: sanitizePlaneObject(msgMvuRaw.initialized_lorebooks ?? {}),
          }
        : safePlain(mvuPlain);
      return {
        id: msg.id,
        message_id: idx,
        name: role === 'user' ? uName : role === 'system' ? 'system' : charName,
        role,
        is_hidden: role === 'system',
        message: String(msg.content ?? ''),
        data: msgData,
        extra,
        swipe_id: swipeId,
        swipes,
        swipes_data: swipes.map(() => safePlain(msgData)),
        swipes_info: swipes.map(() => ({})),
      };
    });
  }

  function buildWorldbookSnapshot(): TavernRuntimeSnapshot['worldbooks'] {
    const ch = opts.currentCharacter?.value ?? null;
    const cid = opts.currentCharacterId?.value ?? ch?.id ?? '';
    const books = opts.worldBooks?.value ?? [];
    const rawBook = (ch?.data_raw as { character_book?: { name?: unknown } } | undefined)?.character_book;
    const embeddedName =
      typeof rawBook?.name === 'string' && rawBook.name.trim() ? rawBook.name.trim() : null;

    const allSet = new Set<string>();
    const globalList: string[] = [];
    const additionalList: string[] = [];
    if (embeddedName) allSet.add(embeddedName);
    for (const b of books) {
      if (!b?.name) continue;
      allSet.add(b.name);
      if (!b.character_id) {
        if (b.enabled !== false) globalList.push(b.name);
      } else if (cid && b.character_id === cid && b.enabled !== false && b.name !== embeddedName) {
        additionalList.push(b.name);
      }
    }
    const charBooks: CharWorldbooks = {
      primary: embeddedName,
      additional: additionalList,
    };
    if (chatWorldbookName) allSet.add(chatWorldbookName);
    return {
      all: Array.from(allSet),
      global: globalList,
      char: charBooks,
      chat: chatWorldbookName,
    };
  }

  function buildRegexSnapshot(): TavernRegex[] {
    const globalList = regexOverrides.global ?? (opts.globalRegexScripts?.value ?? []).map((s) => toTavernRegex(s, 'global'));
    const presetList = regexOverrides.preset ?? (opts.presetRegexScripts?.value ?? []).map((s) => toTavernRegex(s, 'preset'));
    const charList =
      regexOverrides.character ??
      (opts.currentCharacter?.value?.regex_scripts ?? []).map((s) => toTavernRegex(s, 'character'));
    return safePlain([...globalList, ...presetList, ...charList]);
  }

  function buildPresetState(): { presetName: string; presetNames: string[]; presets: Record<string, TavernPresetSnapshot> } {
    const doc = opts.activePreset?.value;
    const loadedName = activePresetNameOverride ?? doc?.name ?? opts.presetName?.value ?? '';
    const baseInUse = presetStore.get('in_use') ?? presetDocToSnapshot(doc, loadedName);
    const presets: Record<string, TavernPresetSnapshot> = { in_use: safePlain(baseInUse) };
    const nameSet = new Set<string>(['in_use']);
    if (loadedName) {
      nameSet.add(loadedName);
      // 仅在 presetStore 中存在独立覆写副本时才单独序列化；默认由沙箱 getPreset(loadedName) 回退至 in_use，避免双倍拷贝
      const explicit = presetStore.get(loadedName);
      if (explicit) presets[loadedName] = safePlain(explicit);
    }
    for (const n of opts.presetNames?.value ?? []) {
      if (n) nameSet.add(n);
    }
    for (const [k, v] of presetStore) {
      nameSet.add(k);
      presets[k] = safePlain(v);
    }
    return { presetName: loadedName, presetNames: Array.from(nameSet), presets };
  }

  function setScopedRegexes(scope: TavernRegexScope, list: TavernRegex[]): void {
    regexOverrides[scope] = safePlain(list.map((r) => ({ ...r, scope })));
    pushSyncDelta({ regexes: buildRegexSnapshot() });
  }

  function upsertPreset(name: string, preset: TavernPresetSnapshot): void {
    const key = name || 'in_use';
    const clean = safePlain(preset);
    presetStore.set(key, clean);
    if (key === 'in_use' && activePresetNameOverride) presetStore.set(activePresetNameOverride, clean);
    if (key !== 'in_use' && key === (activePresetNameOverride ?? opts.activePreset?.value?.name ?? opts.presetName?.value)) {
      presetStore.set('in_use', clean);
    }
    const ps = buildPresetState();
    pushSyncDelta({ presetName: ps.presetName, presetNames: ps.presetNames, presets: ps.presets });
  }

  function selectPreset(name: string): boolean {
    if (!name || name === 'in_use') return false;
    const ps = buildPresetState();
    if (!ps.presetNames.includes(name) && !presetStore.has(name)) return false;
    activePresetNameOverride = name;
    const target = presetStore.get(name);
    if (target) presetStore.set('in_use', safePlain(target));
    const next = buildPresetState();
    pushSyncDelta({ presetName: next.presetName, presetNames: next.presetNames, presets: next.presets });
    return true;
  }

  function setChatWorldbookName(name: string | null): void {
    chatWorldbookName = name;
    pushSyncDelta({ worldbooks: buildWorldbookSnapshot() });
  }

  const unwrapMvuObj = (
    src:
      | {
          stat_data?: Record<string, unknown>;
          display_data?: Record<string, unknown>;
          delta_data?: Record<string, unknown>;
          schema?: unknown;
          initialized_lorebooks?: unknown;
        }
      | null
      | undefined,
    markUnwrapped = false,
  ) => ({
    stat_data: sanitizePlaneObject(unwrapStatTree(src?.stat_data ?? {})),
    display_data: sanitizePlaneObject(unwrapStatTree(src?.display_data ?? src?.stat_data ?? {})),
    delta_data: sanitizePlaneObject(src?.delta_data ?? {}),
    schema: sanitizePlaneObject((src?.schema as Record<string, unknown> | undefined) ?? { type: 'object', properties: {} }),
    initialized_lorebooks: sanitizePlaneObject(
      (src?.initialized_lorebooks as Record<string, unknown> | undefined) ?? {},
    ) as Record<string, unknown[]>,
    ...(markUnwrapped ? { mvuUnwrapped: true } : {}),
  });

  function buildSnapshot(overrides: Partial<TavernRuntimeSnapshot> = {}): TavernRuntimeSnapshot {
    const ch = opts.currentCharacter?.value ?? null;
    const cid = opts.currentCharacterId?.value ?? ch?.id ?? '';
    const charName = ch?.chara_name || ch?.name || '';
    const charAvatar = ch?.avatar_path ? `/api/avatars/${ch.avatar_path.split(/[\\/]/).pop()}` : '';
    const uName = opts.userName?.value?.trim() || '用户';
    const messages = buildSnapshotMessages();
    const mvu = unwrapMvuObj(opts.mvuVariables?.value, true);
    const storedGlobal = cid ? readStoredGlobals(cid) : {};
    const mergedGlobal = { ...storedGlobal, ...scopeVars.global };
    scopeVars.global = mergedGlobal;

    const presetState = buildPresetState();
    const base: TavernRuntimeSnapshot = {
      version: '1.13.0',
      sessionId: opts.sessionId?.value ?? null,
      characterId: cid,
      characterName: charName,
      charAvatarPath: charAvatar,
      userName: uName,
      userAvatarPath: opts.userAvatarPath?.value ?? '',
      generating: Boolean(opts.generating?.value),
      currentMessageId: messages.length > 0 ? messages.length - 1 : -1,
      lastMessageId: messages.length - 1,
      iframeName: 'TH-frame',
      scriptId: 'kedai-script',
      messages,
      variables: safePlain({
        global: mergedGlobal,
        preset: scopeVars.preset,
        character: scopeVars.character,
        chat: scopeVars.chat,
        script: scopeVars.script,
        extension: scopeVars.extension,
      }),
      mvu,
      worldbooks: buildWorldbookSnapshot(),
      sharedGlobals: safePlain(sharedGlobals),
      charData: ch
        ? sanitizePlaneObject({
            name: charName,
            creator: ch.creator ?? null,
            character_version: ch.character_version ?? null,
            creator_notes: ch.creator_notes ?? null,
          })
        : null,
      characters: charName ? [{ id: cid, name: charName, avatar_path: charAvatar }] : [],
      chatMetadata: {},
      presetName: presetState.presetName,
      presetNames: presetState.presetNames,
      presets: presetState.presets,
      modelName: opts.modelName?.value?.trim() || '',
      regexes: buildRegexSnapshot(),
      characterRegexEnabled: opts.characterRegexEnabled?.value ?? true,
      audio: readAudioSnapshot(),
    };
    return { ...base, ...overrides };
  }

  function pushSyncDelta(delta: TavernRuntimeDelta, excludeKey?: string): void {
    pruneDisconnected();
    if (frames.size === 0) return;
    const plain = safePlain(delta);
    for (const [k, rec] of frames) {
      if (excludeKey && k === excludeKey) continue;
      try {
        rec.win.postMessage({ channel: rec.channel, nonce: rec.nonce, type: 'sync-delta', delta: plain }, '*');
      } catch {
        /* 已销毁窗口静默忽略 */
      }
    }
  }

  function relayCrossEvent(
    name: string,
    args: unknown[] = [],
    sourceKey?: string,
    filter?: (rec: RegisteredHubFrame) => boolean,
  ): void {
    if (!name || relayDepth >= MAX_RELAY_DEPTH) return;
    pruneDisconnected();
    if (frames.size === 0) return;
    const plainArgs = safePlain(Array.isArray(args) ? args : [args]);
    relayDepth += 1;
    try {
      for (const [k, rec] of frames) {
        if (sourceKey && k === sourceKey) continue;
        if (filter && !filter(rec)) continue;
        try {
          rec.win.postMessage(
            { channel: rec.channel, nonce: rec.nonce, type: 'cross-event', name, args: plainArgs },
            '*',
          );
        } catch {
          /* 已销毁窗口静默忽略 */
        }
      }
    } finally {
      relayDepth -= 1;
    }
  }

  function broadcastLifecycleEvent(name: string, ...args: unknown[]): void {
    relayCrossEvent(name, args);
  }

  function relayGlobalInit(name: string, value: unknown, sourceKey?: string): void {
    if (!name) return;
    const plainVal = safePlain(value);
    sharedGlobals[name] = plainVal;
    if (sourceKey) sharedGlobalOwners.set(name, sourceKey);
    else sharedGlobalOwners.delete(name);
    pruneDisconnected();
    for (const [k, rec] of frames) {
      if (sourceKey && k === sourceKey) continue;
      try {
        rec.win.postMessage(
          { channel: rec.channel, nonce: rec.nonce, type: 'global-init', name, value: plainVal },
          '*',
        );
      } catch {
        /* 忽略 */
      }
    }
  }

  // 变量接口给出完整服务端快照，卡片和插件还可维护仅本地存在的字段。
  // 仅删除前一次服务端持有、本次已清除的字段。等待期间的本地编辑优先。
  type Vars = Record<string, unknown>;
  type SlashVars = Pick<SlashExecResult, 'session_vars' | 'global_vars' | 'variables_changed'>;
  let slashSequence = 0;
  let latestSlash = 0;
  const knownVars: Record<'chat' | 'global', Vars> = { chat: {}, global: {} };
  function changed(a: Vars, b: Vars, key: string): boolean {
    if (Object.hasOwn(a, key) !== Object.hasOwn(b, key)) return true;
    return !Object.is(a[key], b[key]) && JSON.stringify(a[key]) !== JSON.stringify(b[key]);
  }
  function beginSlashVarUpdate() {
    const sequence = ++slashSequence;
    const cid = opts.currentCharacterId?.value ?? '';
    const original = { chat: scopeVars.chat, global: scopeVars.global };
    const stored = readStoredGlobals(cid);
    return (payload: SlashVars) => {
      if (disposed || sequence <= latestSlash) return;
      latestSlash = sequence;
      const deltaVars: Partial<TavernRuntimeSnapshot['variables']> = {};
      for (const scope of ['chat', 'global'] as const) {
        const value = scope === 'chat' ? payload.session_vars : payload.global_vars;
        if (!value || typeof value !== 'object' || Array.isArray(value)) continue;
        const snapshot = safePlain(value);
        const prior = knownVars[scope];
        knownVars[scope] = snapshot;
        const local = scopeVars[scope];
        const disk = scope === 'global' ? readStoredGlobals(cid) : {};
        const next = new Map(Object.entries({ ...disk, ...local }));
        // 重入后相同值写入或读取不改变服务器值。只补从未见过的缺项，
        // 不能覆盖卡片自己的值，也不能恢复脚本已经主动删去的变量。
        if (payload.variables_changed === false) {
          let added = false;
          for (const [key, item] of Object.entries(snapshot)) {
            if (next.has(key) || Object.hasOwn(prior, key) || changed(original[scope], local, key) ||
                (scope === 'global' && changed(stored, disk, key))) continue;
            next.set(key, item);
            added = true;
          }
          if (!added) continue;
        } else {
          const keys = new Set([...Object.keys(prior), ...Object.keys(snapshot)]);
          if (scope === 'global') {
            for (const key of [...Object.keys(stored), ...Object.keys(disk)]) {
              if (changed(stored, disk, key)) keys.add(key);
            }
          }
          for (const key of keys) {
            if (changed(original[scope], local, key)) continue;
            if (scope === 'global' && changed(stored, disk, key)) {
              if (Object.hasOwn(disk, key)) next.set(key, disk[key]);
              else next.delete(key);
            } else if (Object.hasOwn(snapshot, key)) {
              if (changed(prior, snapshot, key) || !next.has(key)) next.set(key, snapshot[key]);
            } else if (!changed(prior, local, key)) {
              next.delete(key);
            }
          }
        }
        scopeVars[scope] = Object.fromEntries(next);
        deltaVars[scope] = scopeVars[scope];
        if (scope === 'global' && cid) writeStoredGlobals(cid, scopeVars.global);
      }
      if (Object.keys(deltaVars).length) pushSyncDelta({ variables: deltaVars });
    };
  }
  function applySlashVarUpdates(payload: SlashVars): void {
    beginSlashVarUpdate()(payload);
  }

  /** 处理来自任一已注册 iframe 的 Phase 2 标准上行消息；命中返回 true */
  function handleFrameMessage(
    data: Record<string, unknown> | null | undefined,
    sender: { channel: string; nonce: string; win?: RegisteredHubFrame['win'] | null },
  ): boolean {
    if (!data || typeof data.type !== 'string') return false;
    const sourceKey = keyOf(sender.channel, sender.nonce);
    const owner = frames.get(sourceKey);
    if (disposed || !owner || (sender.win && owner.win !== sender.win)) return false;
    const stillHere = () => !disposed && frames.get(sourceKey) === owner && (!owner.frame || owner.frame.isConnected);
    if (!stillHere()) return false;

    if (data.type === 'cross-event') {
      const name = typeof data.name === 'string' ? data.name : '';
      const args = Array.isArray(data.args) ? data.args : [];
      if (name) relayCrossEvent(name, args, sourceKey);
      return true;
    }

    if (data.type === 'global-init') {
      const name = typeof data.name === 'string' ? data.name : '';
      if (name) relayGlobalInit(name, data.value, sourceKey);
      return true;
    }

    if (data.type === 'host-style') {
      const container = opts.scrollArea?.value;
      if (container) {
        upsertHostScopedStyle(container, String(data.id ?? ''), String(data.css ?? ''));
      }
      return true;
    }

    if (data.type === 'host-chat-attr') {
      const container = opts.scrollArea?.value;
      if (container) {
        const op = data.op === 'remove' ? 'remove' : 'set';
        applyHostChatDataAttr(container, op, String(data.name ?? ''), typeof data.value === 'string' ? data.value : '');
      }
      return true;
    }

    if (data.type === 'vars-sync') {
      const scope = String(data.scope ?? 'chat');
      const vars = data.variables && typeof data.variables === 'object' && !Array.isArray(data.variables)
        ? safePlain(data.variables as Record<string, unknown>)
        : {};
      if (scope === 'global' || scope === 'preset' || scope === 'character' || scope === 'chat') {
        scopeVars[scope] = vars;
        if (scope === 'global' && opts.currentCharacterId?.value) writeStoredGlobals(opts.currentCharacterId.value, vars);
        pushSyncDelta({ variables: { [scope]: vars } }, sourceKey);
      } else if (scope === 'script' || scope === 'extension') {
        const subId =
          scope === 'script'
            ? (typeof data.script_id === 'string' && data.script_id ? data.script_id : 'kedai-script')
            : (typeof data.extension_id === 'string' && data.extension_id ? data.extension_id : 'default');
        scopeVars[scope][subId] = vars;
        pushSyncDelta({ variables: { [scope]: scopeVars[scope] } }, sourceKey);
      }
      return true;
    }

    if (data.type === 'tavern-slash') {
      const id = typeof data.id === 'string' ? data.id : '';
      const command = typeof data.command === 'string' ? data.command : '';
      const targetWin = sender.win ?? frames.get(sourceKey)?.win;
      const sendReply = (ok: boolean, pipe: string, error?: string): void => {
        if (!targetWin || !id || !stillHere()) return;
        try {
          targetWin.postMessage(
            { channel: sender.channel, nonce: sender.nonce, type: 'tavern-slash-result', id, ok, pipe, error },
            '*',
          );
        } catch {
          /* 忽略 */
        }
      };
      if (!opts.executeSlash) {
        sendReply(false, '', '宿主未绑定 Slash 执行桥');
        return true;
      }
      const apply = beginSlashVarUpdate();
      void opts
        .executeSlash(command, stillHere)
        .then((res) => {
          if (!stillHere()) return;
          if (res.ok && res.variables_changed) {
            apply(res);
          }
          sendReply(res.ok, res.pipe, res.error);
        })
        .catch((err) => {
          sendReply(false, '', err instanceof Error ? err.message : String(err));
        });
      return true;
    }

    if (data.type === 'inject-prompts') {
      const list = Array.isArray(data.prompts) ? (data.prompts as Array<Record<string, unknown>>) : [];
      injectHostPrompts(list, { once: Boolean(data.once), ownerKey: sourceKey });
      return true;
    }

    if (data.type === 'uninject-prompts') {
      const ids = Array.isArray(data.ids) ? data.ids.map(String) : [];
      uninjectHostPrompts(ids);
      return true;
    }

    if (data.type === 'macro-like-register') {
      const src = typeof data.source === 'string' ? data.source : '';
      const flags = typeof data.flags === 'string' ? data.flags.replace(/[^dgimsuvy]/g, '') : 'g';
      if (src && typeof data.replacement === 'string') {
        try {
          registerHostMacroLike(new RegExp(src, flags), data.replacement, sourceKey);
        } catch {
          /* 非法正则静默忽略 */
        }
      }
      return true;
    }

    if (data.type === 'macro-like-unregister') {
      const src = typeof data.source === 'string' ? data.source : '';
      if (src) unregisterHostMacroLike(src, sourceKey);
      return true;
    }

    if (data.type === 'audio') {
      applyHubAudioOp(String(data.op ?? ''), Array.isArray(data.args) ? data.args : []);
      pushSyncDelta({ audio: readAudioSnapshot() });
      return true;
    }

    if (data.type === 'refresh-message') {
      const mid = Number(data.message_id);
      if (Number.isInteger(mid)) {
        opts.onRefreshMessage?.(mid);
        const target = (opts.messages?.value ?? [])[mid];
        const evName = target?.role === 'user' ? 'user_message_rendered' : 'character_message_rendered';
        relayCrossEvent(evName, [mid]);
      }
      return true;
    }

    return false;
  }

  // 订阅 L1 sandboxBroadcast 发出的宿主生命周期事件与 MVU 更新（向非 sandbox 框架转发，避免 sandbox 重复收件）
  const unsubBroadcast = registerRuntimeHubListener({
    onLifecycleEvent: (name, args) => {
      relayCrossEvent(name, args, undefined, (rec) => rec.kind !== 'sandbox');
    },
    onMvuUpdate: (vars, before) => {
      const mvu = unwrapMvuObj(vars, true);
      pushSyncDelta({ mvu });
      const beforeMvu = before ? unwrapMvuObj(before, false) : mvu;
      relayCrossEvent('mag_variable_update_ended', [mvu, beforeMvu], undefined, (rec) => rec.kind !== 'sandbox');
    },
  });

  // 响应式状态变更自动推送 sync-delta
  const stopWatches: Array<() => void> = [];
  if (opts.messages) {
    stopWatches.push(
      watch(
        () => {
          const arr = opts.messages?.value ?? [];
          const last = arr[arr.length - 1];
          return `${arr.length}\u0001${last?.id ?? ''}\u0001${last?.content?.length ?? 0}\u0001${String(last?.extra?.swipe_id ?? '')}`;
        },
        () => {
          const msgs = buildSnapshotMessages();
          pushSyncDelta({ messages: msgs, lastMessageId: msgs.length - 1 });
        },
      ),
    );
  }
  if (opts.generating) {
    stopWatches.push(
      watch(opts.generating, (val) => {
        pushSyncDelta({ generating: Boolean(val) });
      }),
    );
  }
  if (opts.activePreset) {
    stopWatches.push(watch(opts.activePreset, () => {
      presetStore.clear();
      activePresetNameOverride = null;
      regexOverrides.preset = null;
      pushSyncDelta({ ...buildPresetState(), regexes: buildRegexSnapshot() });
    }, { flush: 'sync' }));
  }
  // 必须在旧调用的 Promise 或消息帧进入事件队列之前撤销归属。
  // 新卡片会重新注册，收到新上下文。旧窗口不能接收新角色和会话数据。
  function releaseConversation() {
    cleanupHostStyleBridge(opts.scrollArea?.value);
    for (const key of frames.keys()) cleanupFrameOwnership(key);
    frames.clear();
    for (const name of Object.keys(sharedGlobals)) delete sharedGlobals[name];
    sharedGlobalOwners.clear();
    latestSlash = ++slashSequence;
    knownVars.chat = {};
    scopeVars.chat = {};
    scopeVars.script = {};
    scopeVars.extension = {};
    chatWorldbookName = null;
  }
  if (opts.sessionId) {
    stopWatches.push(watch(opts.sessionId, releaseConversation, { flush: 'sync' }));
  }
  if (opts.currentCharacterId) {
    stopWatches.push(watch(opts.currentCharacterId, () => {
      releaseConversation();
      knownVars.global = {};
      scopeVars.global = {};
      scopeVars.character = {};
      regexOverrides.character = null;
    }, { flush: 'sync' }));
  }
  if (opts.globalRegexScripts || opts.presetRegexScripts) {
    stopWatches.push(
      watch(
        () => [opts.globalRegexScripts?.value?.length ?? 0, opts.presetRegexScripts?.value?.length ?? 0],
        () => {
          pushSyncDelta({ regexes: buildRegexSnapshot() });
        },
      ),
    );
  }
  if (opts.modelName) {
    stopWatches.push(
      watch(opts.modelName, (val) => {
        pushSyncDelta({ modelName: (val ?? '').trim() });
      }),
    );
  }
  if (opts.worldBooks) {
    stopWatches.push(
      watch(
        () => (opts.worldBooks?.value ?? []).map((b) => `${b.id}:${b.name}:${b.enabled}:${b.character_id ?? ''}`).join('|'),
        () => {
          pushSyncDelta({ worldbooks: buildWorldbookSnapshot() });
        },
      ),
    );
  }

  function dispose(): void {
    if (disposed) return;
    disposed = true;
    unsubBroadcast();
    for (const stop of stopWatches) stop();
    stopWatches.length = 0;
    cleanupHostStyleBridge(opts.scrollArea?.value);
    for (const k of frames.keys()) cleanupFrameOwnership(k);
    frames.clear();
  }

  if (getCurrentInstance()) {
    onBeforeUnmount(dispose);
  }

  return {
    registerFrame,
    unregisterFrame,
    unregisterByWindow,
    getRegisteredCount: () => {
      pruneDisconnected();
      return frames.size;
    },
    buildSnapshot,
    pushSyncDelta,
    relayCrossEvent,
    broadcastLifecycleEvent,
    relayGlobalInit,
    beginSlashVarUpdate,
    applySlashVarUpdates,
    setScopedRegexes,
    currentScriptPreset: () => disposed ? null : opts.activePreset?.value,
    upsertPreset,
    selectPreset,
    getChatWorldbookName: () => chatWorldbookName,
    setChatWorldbookName,
    handleFrameMessage,
    dispose,
  };
}

export type TavernRuntimeHub = ReturnType<typeof useTavernRuntimeHub>;
