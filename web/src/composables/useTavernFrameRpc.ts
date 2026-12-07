// 远程资源卡片 TavernHelper RPC 处理器（getChatMessages / setChatMessages / triggerSlash / generate 等）。
import { authorizedFetch, BASE } from '../api/client';
import { getCharacterWorldEntries, saveCharacterWorldEntries } from '../api/worldbooks';
import { unwrapStatTree } from '../mvu/unwrap';
import { showToast } from './useFeedback';
import {
  characterGreetingsOf,
  logTavernCall,
  reportFrameTelemetry,
  sanitizePlaneObject,
  splitSlashPipeline,
  stripLeadingNamedArgs,
  TAVERN_CALL_THROTTLED,
  TAVERN_CALL_TOTAL_MAX,
  TAVERN_CALL_WINDOW_MAX,
  TAVERN_CALL_WINDOW_MS,
  type ResourceEntry,
  type UseResourceFramesOptions,
} from './resourceFrameUtils';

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
    if (!win || !m.callId) return;
    const reply = (ok: boolean, value?: unknown, error?: string): void => {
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
      for (const raw of patches) {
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
          await saveCharacterWorldEntries(cid, next);
        }
        reply(true, null);
      } catch (err) {
        reply(false, undefined, err instanceof Error ? err.message : String(err));
      }
      return;
    }
    if (m.method === 'triggerSlash') {
      const command = typeof m.args === 'string' ? m.args.trim() : '';
      const segments = splitSlashPipeline(command);
      if (segments.length === 0) {
        reply(false, undefined, 'MoriTavern 未实现该指令:(空)');
        return;
      }
      const greetings = characterGreetingsOf(opts.currentCharacter.value);
      const list = opts.messages?.value ?? [];
      let handledAny = false;
      let lastUnsupported = '';
      for (let i = 0; i < segments.length; i += 1) {
        const seg = segments[i];
        const cmdMatch = /^\/([a-z0-9_-]+)(?:\s+([\s\S]*))?$/i.exec(seg);
        if (!cmdMatch) continue;
        const cmd = cmdMatch[1].toLowerCase();
        const rest = (cmdMatch[2] ?? '').trim();

        if (cmd === 'swipes-go' || cmd === 'setswipe' || cmd === 'swipe' || cmd === 'swipes') {
          if (!opts.onSwitchGreeting) {
            reply(false, undefined, '当前界面不支持切换开场白');
            return;
          }
          const arg = stripLeadingNamedArgs(rest).toLowerCase();
          const curIdx = list[0] ? Math.max(0, greetings.findIndex((g) => g === list[0].content)) : 0;
          let targetIdx: number | null = null;
          if (arg === 'left' || arg === 'prev' || arg === 'previous') {
            targetIdx = Math.max(0, curIdx - 1);
          } else if (arg === 'right' || arg === 'next' || arg === '') {
            targetIdx = greetings.length > 0 ? Math.min(greetings.length - 1, curIdx + 1) : curIdx + 1;
          } else {
            const parsed = Number(arg.split(/\s+/)[0]);
            if (Number.isFinite(parsed) && parsed >= 0) {
              targetIdx = greetings.length > 0 ? Math.min(Math.floor(parsed), greetings.length - 1) : Math.floor(parsed);
            }
          }
          if (targetIdx !== null) {
            await opts.onSwitchGreeting(targetIdx);
            handledAny = true;
          }
          continue;
        }
        if (cmd === 'send' || cmd === 'sendas') {
          const text = stripLeadingNamedArgs(rest);
          if (text) {
            const hasLaterTrigger = segments.slice(i + 1).some((s) => /^\/(trigger|gen|generate|continue)\b/i.test(s));
            if (hasLaterTrigger) {
              entry.pendingCardTexts = [...(entry.pendingCardTexts ?? []), text];
            } else if (opts.onCardSend) {
              opts.onCardSend(text);
            }
            handledAny = true;
          }
          continue;
        }
        if (cmd === 'setinput') {
          if (opts.onCardFill) opts.onCardFill(rest);
          handledAny = true;
          continue;
        }
        if (cmd === 'echo') {
          const text = stripLeadingNamedArgs(rest);
          if (text) showToast(text, 'info');
          handledAny = true;
          continue;
        }
        if (cmd === 'trigger' || cmd === 'gen' || cmd === 'generate' || cmd === 'continue') {
          const pending = (entry.pendingCardTexts ?? []).join('\n');
          entry.pendingCardTexts = [];
          if (!opts.onCardSend) {
            reply(false, undefined, '当前界面不支持从角色卡发起对话');
            return;
          }
          if (pending) opts.onCardSend(pending);
          handledAny = true;
          continue;
        }
        if (
          cmd === 'setvar' || cmd === 'addvar' || cmd === 'flushvar' || cmd === 'getvar'
          || cmd === 'setglobalvar' || cmd === 'getglobalvar' || cmd === 'let' || cmd === 'var'
          || cmd === 'pass' || cmd === 'delay'
        ) {
          handledAny = true;
          continue;
        }
        lastUnsupported = seg;
      }
      if (!handledAny && lastUnsupported) {
        reply(false, undefined, `MoriTavern 未实现该指令:${lastUnsupported}`);
        return;
      }
      reply(true, null);
      return;
    }
    if (m.method !== 'generate') {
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
      const a = (m.args ?? {}) as {
        user_input?: string;
        injects?: Array<{ role?: string; content?: string; position?: string }>;
        overrides?: { chat_history?: { prompts?: Array<{ role?: string; content?: string }> } };
        /** 模板侧并入的预设提示词(作者页 replacePreset 注入的防掉格式提示等),位于历史之后、注入之前 */
        __preset_prompts?: Array<{ role?: string; content?: string }>;
      };
      const messages: Array<{ role: string; content: string }> = [];
      for (const p of a.overrides?.chat_history?.prompts ?? []) {
        if (p?.role && typeof p.content === 'string') messages.push({ role: p.role, content: p.content });
      }
      for (const p of a.__preset_prompts ?? []) {
        if ((p?.role === 'user' || p?.role === 'system') && typeof p.content === 'string') {
          messages.push({ role: p.role, content: p.content });
        }
      }
      for (const inj of a.injects ?? []) {
        if (inj?.role === 'system' && typeof inj.content === 'string') {
          messages.push({ role: 'system', content: inj.content });
        }
      }
      if (typeof a.user_input === 'string' && a.user_input.trim()) {
        messages.push({ role: 'user', content: a.user_input });
      }
      if (messages.length === 0) {
        reply(false, undefined, '消息列表为空');
        return;
      }
      const res = await authorizedFetch(`${BASE}/chat/generate-raw`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        // character_id 触发后端世界书匹配注入(对齐酒馆 generate 语义):
        // 作者页只自组历史与 user_input,世界书关键字命中(如吸血鬼卡 "system log"
        // 触发的输出格式规范)由后端注入,缺失会让模型自由发挥 → 游戏自检「丢格式」
        body: JSON.stringify({ messages, character_id: opts.currentCharacterId.value ?? undefined }),
      });
      const data = (await res.json().catch(() => ({}))) as {
        ok?: boolean;
        text?: string;
        error?: string;
        /** 后端注入的世界书条目 comment 清单,空数组/缺失即「未注入」 */
        injected?: string[];
      };
      if (data.ok && typeof data.text === 'string') {
        // 注入条数与产出长度写进诊断日志(卡片报「丢格式」时用于区分
        // 「世界书没注入」与「JSON 被 max_tokens 截断」两种故障)
        logTavernCall({
          method: m.method ?? 'generate',
          callId: m.callId,
          ok: true,
          injected: data.injected?.length ?? 0,
          chars: data.text.length,
          characterId: opts.currentCharacterId.value ?? null,
        });
        reply(true, data.text);
      } else {
        logTavernCall({
          method: m.method ?? 'generate',
          callId: m.callId,
          ok: false,
          error: data.error ?? `HTTP ${res.status}`,
          characterId: opts.currentCharacterId.value ?? null,
        });
        reply(false, undefined, data.error ?? `HTTP ${res.status}`);
      }
    } catch (e) {
      reply(false, undefined, String((e as Error).message || '桥接失败'));
    }
  }

  return { readChatMessages, handleTavernCall };
}
