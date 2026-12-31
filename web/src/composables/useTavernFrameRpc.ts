// 远程资源卡片 TavernHelper RPC 处理器（getChatMessages / setChatMessages / triggerSlash / generate 等）。
import { getCharacterWorldEntries, saveCharacterWorldEntries } from '../api/worldbooks';
import { unwrapStatTree } from '../mvu/unwrap';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import type { TavernPresetSnapshot, TavernRegex } from '../utils/tavernRuntimeTypes';
import {
  characterGreetingsOf,
  logTavernCall,
  reportFrameTelemetry,
  sanitizePlaneObject,
  TAVERN_CALL_THROTTLED,
  TAVERN_CALL_TOTAL_MAX,
  TAVERN_CALL_WINDOW_MAX,
  TAVERN_CALL_WINDOW_MS,
  type ResourceEntry,
  type UseResourceFramesOptions,
} from './resourceFrameUtils';
import {
  dispatchWorldbookRpc,
  getOrCreateChatWorldbookHost,
  loadPresetHost,
  replacePresetHost,
  replaceTavernRegexesHost,
  runTavernGenerate,
  stopAllGeneration,
  stopGenerationById,
} from './useTavernPhase5Host';

type ExecuteTavernSlashFn = typeof import('./useTavernSlashBridge').executeTavernSlash;
let cachedExecuteTavernSlash: ExecuteTavernSlashFn | null = null;

export async function preloadTavernSlashBridge(): Promise<ExecuteTavernSlashFn> {
  if (cachedExecuteTavernSlash) return cachedExecuteTavernSlash;
  const mod = await import('./useTavernSlashBridge');
  cachedExecuteTavernSlash = mod.executeTavernSlash;
  return cachedExecuteTavernSlash;
}

export function createTavernFrameRpc(opts: UseResourceFramesOptions) {
  /**
   * 酒馆 getChatMessages 的宿主实现(只读)。
   * 酒馆消息对象的关键字段:`message_id` / `role` / `message` / `data`;
   * 整页卡从 `data.stat_data` 里取 MVU 变量树,故把当前会话变量快照挂到每条消息上
   * (kedai 的 MVU 变量本就是会话级一份,不做按楼层分叉,语义等同)。
   * ids 支持:单 id、id 数组、楼层序号(数字)、'latest';缺省/null 返回全部。
   */
  function readChatMessages(args: unknown): Array<Record<string, unknown>> {
    // 与 boot 处同源:下发给作者脚本的 stat_data 必须是裸值(酒馆口径)。
    const snapshot = {
      stat_data: sanitizePlaneObject(unwrapStatTree(opts.mvuVariables?.value?.stat_data ?? {})),
      display_data: sanitizePlaneObject(unwrapStatTree(opts.mvuVariables?.value?.display_data ?? {})),
    };
    const list = opts.messages?.value ?? [];
    const greetings = characterGreetingsOf(opts.currentCharacter.value);
    const rows = list.map((msg, index) => {
      const isGreetingFloor = index === 0 && msg.role === 'assistant' && greetings.length > 0;
      const swipes = isGreetingFloor ? greetings : [msg.content];
      const matchedIdx = isGreetingFloor ? greetings.findIndex((g) => g === msg.content) : 0;
      const swipeId = matchedIdx >= 0 ? matchedIdx : 0;
      return {
        message_id: index,
        db_id: msg.id,
        id: msg.id,
        role: msg.role,
        name: msg.role === 'user' ? 'user' : (opts.currentCharacter.value?.chara_name || opts.currentCharacter.value?.name || 'character'),
        message: msg.content,
        content: msg.content,
        swipe_id: swipeId,
        swipes,
        swipes_data: swipes.map(() => JSON.parse(JSON.stringify(snapshot))),
        swipes_info: swipes.map(() => ({})),
        data: JSON.parse(JSON.stringify(snapshot)) as Record<string, unknown>,
        index,
      };
    });
    const raw = Array.isArray(args) ? args[0] : args;
    const ids: unknown[] = Array.isArray(raw) ? raw : [raw];
    if (ids.length === 0 || ids[0] === null || ids[0] === undefined || ids[0] === 'all') return rows;
    const picked: Array<Record<string, unknown>> = [];
    const pushByIdx = (idx: number): void => {
      const resolved = idx < 0 ? rows.length + idx : idx;
      const item = rows[resolved];
      if (item && !picked.includes(item)) picked.push(item);
    };
    for (const id of ids) {
      if (typeof id === 'string') {
        const s = id.trim();
        if (!s || s === 'all') return rows;
        if (s === 'latest') {
          if (rows.length > 0) pushByIdx(rows.length - 1);
          continue;
        }
        const rangeM = /^(-?\d+)\s*-\s*(?:(-?\d+)|\{\{\s*lastMessageId\s*\}\})$/i.exec(s);
        if (rangeM) {
          const startRaw = Number(rangeM[1]);
          const endRaw = rangeM[2] !== undefined ? Number(rangeM[2]) : Math.max(0, rows.length - 1);
          const start = Math.max(0, startRaw < 0 ? rows.length + startRaw : startRaw);
          const end = Math.min(rows.length - 1, endRaw < 0 ? rows.length + endRaw : endRaw);
          for (let i = start; i <= end; i += 1) pushByIdx(i);
          continue;
        }
        if (/^-?\d+$/.test(s)) {
          pushByIdx(Number(s));
          continue;
        }
      }
      if (typeof id === 'number' && Number.isFinite(id)) {
        pushByIdx(Math.trunc(id));
        continue;
      }
      const hit = rows.find((r) => r.id === id);
      if (hit && !picked.includes(hit)) picked.push(hit);
    }
    return picked;
  }

  async function handleTavernCall(
    entry: ResourceEntry,
    m: { callId?: string; method?: string; args?: unknown },
  ): Promise<void> {
    // 调试痕迹:资源页 RPC 调用记录(桥入口先记一条,便于确认调用是否到达宿主)
    logTavernCall({ method: m.method, callId: m.callId, phase: 'received' });
    const win = entry.frame.contentWindow;
    const isCurrent = entry.isCurrent ?? (() => true);
    if (!win || !m.callId || !isCurrent()) return;
    const reply = (ok: boolean, value?: unknown, error?: string): void => {
      if (!isCurrent()) return;
      if (!ok && error) {
        reportFrameTelemetry({ kind: 'tavern-call-error', method: m.method ?? 'unknown', message: error.slice(0, 300), ok: false });
      }
      let plainValue = value;
      if (plainValue !== undefined) {
        try {
          plainValue = JSON.parse(JSON.stringify(plainValue)) as unknown;
        } catch {
          /* 保持原值 */
        }
      }
      win.postMessage(
        { channel: 'kedai-resource-frame-v1', nonce: entry.nonce, type: 'tavern-result', callId: m.callId, ok, value: plainValue, error },
        '*',
      );
    };
    // 读消息(酒馆 getChatMessages):整页前端卡用它把「当前楼层 + 该楼层的变量树」
    // 读出来初始化界面(露出日记卡:`getChatMessages(getCurrentMessageId())[0].data.stat_data`)。
    // kedai 的 MVU 变量是会话级一份,这里把当前快照挂到每条消息的 data 上,与
    // TavernHelper.generate 的变量语义一致;不含世界书/正文改写,纯只读。
    if (m.method === 'preset-switches') {
      const request = Array.isArray(m.args) ? m.args[0] : null;
      const ok = await opts.onPresetSwitches?.(entry, request).catch(() => false);
      reply(true, { ok: ok === true });
      return;
    }
    if (m.method === 'getChatMessages') {
      reply(true, readChatMessages(m.args));
      return;
    }
    // 整页前端卡「先落消息、再触发生成」的两步(酒馆同款裸全局,见 installStGlobals):
    // createChatMessages 只暂存正文,收到 /trigger 才真正交给宿主发起一轮生成。
    if (m.method === 'createChatMessages') {
      const list = Array.isArray(m.args) ? m.args : [];
      const staged: string[] = [];
      for (const item of list) {
        if (!item || typeof item !== 'object') continue;
        const rec = item as { role?: unknown; message?: unknown };
        const text = typeof rec.message === 'string' ? rec.message.trim() : '';
        if (text && (rec.role === undefined || rec.role === 'user')) staged.push(text);
      }
      entry.pendingCardTexts = staged;
      reply(true, null);
      return;
    }
    if (m.method === 'fillInput') {
      const text = typeof m.args === 'string' ? m.args : '';
      if (opts.onCardFill) {
        opts.onCardFill(text);
        reply(true, null);
      } else {
        reply(false, undefined, '当前界面不支持回填输入框');
      }
      return;
    }
    if (m.method === 'switchGreeting') {
      const greetings = characterGreetingsOf(opts.currentCharacter.value);
      const idx = Number(m.args);
      if (!opts.onSwitchGreeting) {
        reply(false, undefined, '当前界面不支持切换开场白');
        return;
      }
      if (!Number.isFinite(idx) || idx < 0) {
        reply(false, undefined, `无效的开场索引:${String(m.args)}`);
        return;
      }
      const clamped = greetings.length > 0 ? Math.min(Math.floor(idx), greetings.length - 1) : Math.floor(idx);
      try {
        await opts.onSwitchGreeting(clamped);
        reply(true, clamped);
      } catch (err) {
        reply(false, undefined, err instanceof Error ? err.message : String(err));
      }
      return;
    }
    if (m.method === 'setChatMessages') {
      const rawArgs = Array.isArray(m.args) ? m.args[0] : m.args;
      const patches = Array.isArray(rawArgs) ? rawArgs : (rawArgs ? [rawArgs] : []);
      const list = opts.messages?.value ?? [];
      const greetings = characterGreetingsOf(opts.currentCharacter.value);
      try {
        for (const raw of patches) {
          if (!isCurrent()) return;
          if (!raw || typeof raw !== 'object') continue;
          const p = raw as { message_id?: unknown; id?: unknown; swipe_id?: unknown; message?: unknown; content?: unknown };
          const rawMid = p.message_id !== undefined && p.message_id !== null ? p.message_id : p.id;
          const midNum = rawMid === undefined || rawMid === null ? 0 : (typeof rawMid === 'number' ? rawMid : Number(rawMid));
          // 优先处理开场路线切换（swipe_id 0-based，社区多路线开场卡核心接口）
          const parsedSwipe = (p.swipe_id !== undefined && p.swipe_id !== null) ? Number(p.swipe_id) : NaN;
          if (Number.isInteger(parsedSwipe) && parsedSwipe >= 0 && (midNum === 0 || list.length <= 1)) {
            if (opts.onSwitchGreeting) {
              const clamped = greetings.length > 0 ? Math.min(parsedSwipe, greetings.length - 1) : parsedSwipe;
              await opts.onSwitchGreeting(clamped);
            } else {
              reply(false, undefined, '当前界面不支持切换开场白');
              return;
            }
            continue;
          }
          const nextText = typeof p.message === 'string' ? p.message : (typeof p.content === 'string' ? p.content : null);
          if (nextText !== null) {
            if (midNum === 0 && opts.onSwitchGreeting && greetings.length > 0) {
              const matchedGreetingIdx = greetings.findIndex((g) => g === nextText);
              if (matchedGreetingIdx >= 0) {
                await opts.onSwitchGreeting(matchedGreetingIdx);
                continue;
              }
            }
            if (opts.onUpdateMessage) {
              const target = Number.isInteger(midNum) && midNum >= 0 && midNum < list.length
                ? list[midNum]
                : list.find((item) => item.id === rawMid);
              if (target && typeof target.id === 'number') {
                await opts.onUpdateMessage(target.id, nextText);
              }
            }
          }
        }
      } catch (error) {
        reply(false, undefined, error instanceof Error ? error.message : '更新消息失败');
        return;
      }
      reply(true, null);
      return;
    }
    if (m.method === 'updateWorldbookEntries') {
      // 安全白名单：只允许同步角色内嵌世界书条目的 enabled 布尔开关（如开局界面勾选角色登场开关），
      // 严禁作者脚本篡改世界书正文内容，与 cardScriptHost.ts 的安全边界完全一致。
      const cid = opts.currentCharacterId.value;
      const payload = (m.args && typeof m.args === 'object' ? m.args : {}) as {
        patches?: Array<{ uid?: unknown; comment?: unknown; enabled?: unknown }>;
      };
      const patches = Array.isArray(payload.patches) ? payload.patches : [];
      if (!cid || patches.length === 0) {
        reply(true, null);
        return;
      }
      try {
        const current = await getCharacterWorldEntries(cid);
        let changed = false;
        const next = current.map((e) => {
          const hit = patches.find((p) => {
            if (!p || typeof p.enabled !== 'boolean') return false;
            if (p.uid !== undefined && p.uid !== null && Number(p.uid) === e.id) return true;
            if (typeof p.comment === 'string' && p.comment && e.comment && p.comment === e.comment) return true;
            return false;
          });
          if (!hit || typeof hit.enabled !== 'boolean') return e;
          if ((e.enabled !== false) === hit.enabled) return e;
          changed = true;
          return { ...e, enabled: hit.enabled };
        });
        if (changed) {
          if (!isCurrent()) return;
          await saveCharacterWorldEntries(cid, next);
          broadcastCardEvent('worldinfo_updated', String((m.args as { name?: unknown } | undefined)?.name ?? ''), { entries: next });
        }
        reply(true, null);
      } catch (err) {
        reply(false, undefined, err instanceof Error ? err.message : String(err));
      }
      return;
    }
    if (m.method === 'triggerSlash') {
      const command = typeof m.args === 'string' ? m.args.trim() : '';
      const executeTavernSlash = cachedExecuteTavernSlash ?? (await preloadTavernSlashBridge());
      const res = await executeTavernSlash(command, {
        isCurrent,
        getSessionId: () => opts.sessionId?.value ?? null,
        getMessages: () => opts.messages?.value ?? [],
        getGreetings: () => characterGreetingsOf(opts.currentCharacter.value),
        getPendingTexts: () => entry.pendingCardTexts ?? [],
        setPendingTexts: (texts) => {
          entry.pendingCardTexts = texts;
        },
        onCardSend: opts.onCardSend,
        onCardFill: opts.onCardFill,
        onSwitchGreeting: opts.onSwitchGreeting,
        onContinue: opts.onContinue,
        onEmitEvent: (name, args) => {
          if (opts.runtimeHub) opts.runtimeHub.broadcastLifecycleEvent(name, ...args);
          else broadcastCardEvent(name, ...args);
        },
        beginVariableUpdate: opts.runtimeHub?.beginSlashVarUpdate,
      });
      if (!res.ok) {
        reply(false, undefined, res.error ?? 'Slash 指令执行失败');
        return;
      }
      reply(true, res.pipe || null);
      return;
    }
    if (
      m.method === 'stop-generation' ||
      m.method === 'stopGenerationById' ||
      m.method === 'stop-all-generation' ||
      m.method === 'stopAllGeneration' ||
      m.method === 'replace-tavern-regexes' ||
      m.method === 'replaceTavernRegexes' ||
      m.method === 'preset-replace' ||
      m.method === 'replacePreset' ||
      m.method === 'preset-load' ||
      m.method === 'loadPreset' ||
      m.method === 'chat-worldbook-get-or-create' ||
      m.method === 'getOrCreateChatWorldbook' ||
      m.method === 'lorebook-entries' ||
      m.method === 'lorebook-set' ||
      m.method === 'lorebook-create' ||
      m.method === 'lorebook-delete'
    ) {
      const arr = Array.isArray(m.args) ? m.args : [m.args];
      try {
        if (m.method === 'stop-generation' || m.method === 'stopGenerationById') {
          reply(true, stopGenerationById(String(arr[0] ?? ''), opts.runtimeHub));
        } else if (m.method === 'stop-all-generation' || m.method === 'stopAllGeneration') {
          reply(true, stopAllGeneration(opts.runtimeHub));
        } else if (m.method === 'replace-tavern-regexes' || m.method === 'replaceTavernRegexes') {
          const res = await replaceTavernRegexesHost(
            (Array.isArray(arr[0]) ? arr[0] : []) as TavernRegex[],
            arr[1] && typeof arr[1] === 'object' ? (arr[1] as Record<string, unknown>) : undefined,
            {
              runtimeHub: opts.runtimeHub,
              onSaveGlobalRegex: opts.onSaveGlobalRegex,
              onSaveCharacterRegex: opts.onSaveCharacterRegex,
              onSavePresetRegex: opts.onSavePresetRegex,
            },
          );
          if (!res.ok) reply(false, undefined, res.error ?? '更新正则失败');
          else reply(true, res);
        } else if (m.method === 'preset-replace' || m.method === 'replacePreset') {
          reply(
            true,
            await replacePresetHost(
              typeof arr[0] === 'string' ? arr[0] : 'in_use',
              (arr[1] && typeof arr[1] === 'object' ? arr[1] : {}) as TavernPresetSnapshot,
              opts.runtimeHub,
              opts.onPresetChanged,
              opts.currentCharacterId.value,
            ),
          );
        } else if (m.method === 'preset-load' || m.method === 'loadPreset') {
          reply(true, await loadPresetHost(String(arr[0] ?? ''), opts.runtimeHub, opts.onPresetChanged));
        } else if (m.method === 'chat-worldbook-get-or-create' || m.method === 'getOrCreateChatWorldbook') {
          reply(true, getOrCreateChatWorldbookHost(arr[0] as string | undefined, opts.sessionId?.value, opts.runtimeHub));
        } else {
          const rawBook = (opts.currentCharacter.value?.data_raw as { character_book?: { name?: unknown } } | undefined)?.character_book;
          const primaryName =
            typeof rawBook?.name === 'string' && rawBook.name.trim()
              ? rawBook.name.trim()
              : (opts.currentCharacter.value?.chara_name || opts.currentCharacter.value?.name || null);
          reply(
            true,
            await dispatchWorldbookRpc(m.method, String(arr[0] ?? ''), arr[1], {
              characterId: opts.currentCharacterId.value,
              primaryName,
              runtimeHub: opts.runtimeHub,
            }),
          );
        }
      } catch (err) {
        reply(false, undefined, err instanceof Error ? err.message : String(err));
      }
      return;
    }
    if (m.method !== 'generate' && m.method !== 'generate-raw' && m.method !== 'generateRaw') {
      reply(false, undefined, `不支持的调用:${m.method}`);
      return;
    }
    // FE-5 C:限流在组装参数/发起上游请求**之前**判定(超限调用不消费任何上游资源)
    const now = Date.now();
    entry.callStamps = entry.callStamps.filter((t) => now - t < TAVERN_CALL_WINDOW_MS);
    if (entry.callStamps.length >= TAVERN_CALL_WINDOW_MAX || entry.callCount >= TAVERN_CALL_TOTAL_MAX) {
      logTavernCall({ method: m.method ?? 'generate', callId: m.callId, ok: false, error: 'throttled' });
      reply(false, undefined, TAVERN_CALL_THROTTLED);
      return;
    }
    entry.callStamps.push(now);
    entry.callCount += 1;
    try {
      const genArg = Array.isArray(m.args) ? m.args[0] : m.args;
      const result = await runTavernGenerate(genArg, {
        characterId: opts.currentCharacterId.value,
        readMessages: () => opts.messages?.value ?? [],
        runtimeHub: opts.runtimeHub,
        mode: m.method === 'generate' ? 'generate' : 'generateRaw',
      });
      logTavernCall({
        method: m.method ?? 'generate',
        callId: m.callId,
        ok: true,
        injected: result.injected.length,
        chars: result.text.length,
        characterId: opts.currentCharacterId.value ?? null,
      });
      reply(true, result.text);
    } catch (e) {
      const errMsg = String((e as Error).message || '桥接失败');
      logTavernCall({
        method: m.method ?? 'generate',
        callId: m.callId,
        ok: false,
        error: errMsg,
        characterId: opts.currentCharacterId.value ?? null,
      });
      reply(false, undefined, errMsg);
    }
  }

  return { readChatMessages, handleTavernCall };
}
