// useTavernRuntimeHub.ts — 统一三运行时（sandbox / resource-frame / render-frame）宿主中枢（L2）。
// 职责：
//  1. 维护当前聊天下全部存活 iframe 的注册表（按 channel::nonce 索引，卸载自动清理）；
//  2. 从 Pinia store 同步组装 TavernRuntimeSnapshot，并在消息/MVU/生成态/世界书变化时推送 sync-delta；
//  3. 跨 iframe 中继 cross-event（变长 args，含防回声与重入上限）与 global-init（initializeGlobal）；
//  4. 接收 L1 sandboxBroadcast 发出的宿主生命周期 tavern_events 并广播给全量框架；
//  5. 安全处理 host-style / host-chat-attr / vars-sync / tavern-slash 上行消息。
import { getCurrentInstance, onBeforeUnmount, watch, type Ref } from 'vue';
import type { CharacterRecord, WorldBookRecord } from '../api/types';
import { unwrapStatTree } from '../mvu/unwrap';
import {
  applyHostChatDataAttr,
  cleanupHostStyleBridge,
  upsertHostScopedStyle,
} from '../utils/hostStyleBridge';
import { registerRuntimeHubListener } from '../utils/sandboxBroadcast';
import type {
  CharWorldbooks,
  SlashExecResult,
  SnapshotChatMessage,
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
  executeSlash?: (command: string) => Promise<SlashExecResult>;
  onMvuReplace?: (data: { stat_data?: unknown; display_data?: unknown }) => void;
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
  return `kedai.card-globals.${characterId}`;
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

export function useTavernRuntimeHub(opts: TavernRuntimeHubOptions = {}) {
  const frames = new Map<string, RegisteredHubFrame>();
  const sharedGlobals: Record<string, unknown> = {};
  const scopeVars: TavernRuntimeSnapshot['variables'] = {
    global: {},
    preset: {},
    character: {},
    chat: {},
    script: {},
    extension: {},
  };
  let relayDepth = 0;
  let disposed = false;

  const keyOf = (channel: string, nonce: string): string => `${channel}::${nonce}`;

  function pruneDisconnected(): void {
    for (const [k, rec] of frames) {
      if (rec.frame && !rec.frame.isConnected) frames.delete(k);
    }
  }

  function registerFrame(rec: RegisteredHubFrame): () => void {
    const key = keyOf(rec.channel, rec.nonce);
    frames.set(key, rec);
    return () => {
      if (frames.get(key) === rec) frames.delete(key);
    };
  }

  function unregisterFrame(channel: string, nonce: string): void {
    frames.delete(keyOf(channel, nonce));
  }

  function unregisterByWindow(win: unknown): void {
    for (const [k, rec] of frames) {
      if (rec.win === win) frames.delete(k);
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
    return {
      all: Array.from(allSet),
      global: globalList,
      char: charBooks,
      chat: null,
    };
  }

  function buildSnapshot(overrides: Partial<TavernRuntimeSnapshot> = {}): TavernRuntimeSnapshot {
    const ch = opts.currentCharacter?.value ?? null;
    const cid = opts.currentCharacterId?.value ?? ch?.id ?? '';
    const charName = ch?.chara_name || ch?.name || '';
    const charAvatar = ch?.avatar_path ? `/api/avatars/${ch.avatar_path.split(/[\\/]/).pop()}` : '';
    const uName = opts.userName?.value?.trim() || '用户';
    const messages = buildSnapshotMessages();
    const rawMvu = opts.mvuVariables?.value;
    const mvu = {
      stat_data: sanitizePlaneObject(unwrapStatTree(rawMvu?.stat_data ?? {})),
      display_data: sanitizePlaneObject(unwrapStatTree(rawMvu?.display_data ?? rawMvu?.stat_data ?? {})),
      delta_data: sanitizePlaneObject(rawMvu?.delta_data ?? {}),
      schema: sanitizePlaneObject(rawMvu?.schema ?? { type: 'object', properties: {} }),
      initialized_lorebooks: sanitizePlaneObject(rawMvu?.initialized_lorebooks ?? {}) as Record<string, unknown[]>,
      mvuUnwrapped: true,
    };
    const storedGlobal = cid ? readStoredGlobals(cid) : {};
    const mergedGlobal = { ...storedGlobal, ...scopeVars.global };
    scopeVars.global = mergedGlobal;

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
      characters: charName ? [{ id: cid, name: charName }] : [],
      chatMetadata: {},
      presetName: opts.presetName?.value ?? '',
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

  function applySlashVarUpdates(payload: {
    session_vars?: Record<string, unknown>;
    global_vars?: Record<string, unknown>;
  }): void {
    const deltaVars: Partial<TavernRuntimeSnapshot['variables']> = {};
    if (payload.session_vars && typeof payload.session_vars === 'object') {
      scopeVars.chat = { ...scopeVars.chat, ...safePlain(payload.session_vars) };
      deltaVars.chat = scopeVars.chat;
    }
    if (payload.global_vars && typeof payload.global_vars === 'object') {
      scopeVars.global = { ...scopeVars.global, ...safePlain(payload.global_vars) };
      deltaVars.global = scopeVars.global;
      const cid = opts.currentCharacterId?.value ?? '';
      if (cid) writeStoredGlobals(cid, scopeVars.global);
    }
    if (Object.keys(deltaVars).length > 0) {
      pushSyncDelta({ variables: deltaVars });
    }
  }

  /** 处理来自任一已注册 iframe 的 Phase 2 标准上行消息；命中返回 true */
  function handleFrameMessage(
    data: Record<string, unknown> | null | undefined,
    sender: { channel: string; nonce: string; win?: RegisteredHubFrame['win'] | null },
  ): boolean {
    if (!data || typeof data.type !== 'string') return false;
    const sourceKey = keyOf(sender.channel, sender.nonce);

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
      if (scope === 'global') {
        scopeVars.global = vars;
        const cid = opts.currentCharacterId?.value ?? '';
        if (cid) writeStoredGlobals(cid, vars);
        pushSyncDelta({ variables: { global: vars } }, sourceKey);
      } else if (scope === 'preset') {
        scopeVars.preset = vars;
        pushSyncDelta({ variables: { preset: vars } }, sourceKey);
      } else if (scope === 'character') {
        scopeVars.character = vars;
        pushSyncDelta({ variables: { character: vars } }, sourceKey);
      } else if (scope === 'chat') {
        scopeVars.chat = vars;
        pushSyncDelta({ variables: { chat: vars } }, sourceKey);
      } else if (scope === 'script') {
        const sid = typeof data.script_id === 'string' && data.script_id ? data.script_id : 'kedai-script';
        scopeVars.script[sid] = vars;
        pushSyncDelta({ variables: { script: scopeVars.script } }, sourceKey);
      } else if (scope === 'extension') {
        const eid = typeof data.extension_id === 'string' && data.extension_id ? data.extension_id : 'default';
        scopeVars.extension[eid] = vars;
        pushSyncDelta({ variables: { extension: scopeVars.extension } }, sourceKey);
      }
      return true;
    }

    if (data.type === 'tavern-slash') {
      const id = typeof data.id === 'string' ? data.id : '';
      const command = typeof data.command === 'string' ? data.command : '';
      const targetWin = sender.win ?? frames.get(sourceKey)?.win;
      const sendReply = (ok: boolean, pipe: string, error?: string): void => {
        if (!targetWin || !id) return;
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
      void opts
        .executeSlash(command)
        .then((res) => {
          if (res.variables_changed) {
            applySlashVarUpdates({ session_vars: res.session_vars, global_vars: res.global_vars });
          }
          sendReply(res.ok, res.pipe, res.error);
        })
        .catch((err) => {
          sendReply(false, '', err instanceof Error ? err.message : String(err));
        });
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
      const mvu = {
        stat_data: sanitizePlaneObject(unwrapStatTree(vars.stat_data ?? {})),
        display_data: sanitizePlaneObject(unwrapStatTree(vars.display_data ?? vars.stat_data ?? {})),
        delta_data: sanitizePlaneObject(vars.delta_data ?? {}),
        schema: sanitizePlaneObject(vars.schema ?? { type: 'object', properties: {} }),
        initialized_lorebooks: sanitizePlaneObject(vars.initialized_lorebooks ?? {}) as Record<string, unknown[]>,
        mvuUnwrapped: true,
      };
      pushSyncDelta({ mvu });
      const beforeMvu = before
        ? {
            stat_data: sanitizePlaneObject(unwrapStatTree(before.stat_data ?? {})),
            display_data: sanitizePlaneObject(unwrapStatTree(before.display_data ?? before.stat_data ?? {})),
            delta_data: sanitizePlaneObject(before.delta_data ?? {}),
            schema: sanitizePlaneObject(before.schema ?? { type: 'object', properties: {} }),
            initialized_lorebooks: sanitizePlaneObject(before.initialized_lorebooks ?? {}),
          }
        : mvu;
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
  if (opts.currentCharacterId) {
    stopWatches.push(
      watch(opts.currentCharacterId, () => {
        cleanupHostStyleBridge(opts.scrollArea?.value);
        scopeVars.chat = {};
        scopeVars.character = {};
        const snap = buildSnapshot();
        pushSyncDelta({
          characterId: snap.characterId,
          characterName: snap.characterName,
          charAvatarPath: snap.charAvatarPath,
          worldbooks: snap.worldbooks,
          variables: snap.variables,
        });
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
    applySlashVarUpdates,
    handleFrameMessage,
    dispose,
  };
}

export type TavernRuntimeHub = ReturnType<typeof useTavernRuntimeHub>;
