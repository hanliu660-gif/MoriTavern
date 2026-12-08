// useTavernSlashBridge.ts — 统一 Slash 指令宿主桥（服务 sandbox / resource-frame / render-frame 三类运行时）。
// UI 指令（/send /sendas /setinput /trigger /gen /generate /continue /swipes-go /setswipe /swipe /echo /event-emit /audio*）
// 在宿主直接执行；STscript 变量与控制流指令委托后端 POST /api/sessions/:id/slash 并返回真实 pipe 字符串。
import { executeSessionSlash } from '../api/slash';
import { getAudioController } from '../audioController';
import type { AudioChannelSettings, AudioChannelType } from '../api/types';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import type { SlashExecResult } from '../utils/tavernRuntimeTypes';
import { splitSlashPipeline, stripLeadingNamedArgs } from './resourceFrameUtils';
import { showToast } from './useFeedback';

export interface TavernSlashBridgeOptions {
  getSessionId?: () => string | null;
  getMessages?: () => Array<{ id?: string | number; role: string; content: string }>;
  getGreetings?: () => string[];
  getPendingTexts?: () => string[];
  setPendingTexts?: (texts: string[]) => void;
  onCardSend?: (text: string) => void | Promise<void>;
  onCardFill?: (text: string) => void;
  onSwitchGreeting?: (index: number) => void | Promise<void>;
  onContinue?: () => void | Promise<void>;
  onEmitEvent?: (name: string, args: unknown[]) => void;
  onVariablesChanged?: (payload: {
    session_vars?: Record<string, unknown>;
    global_vars?: Record<string, unknown>;
  }) => void;
  /** 可注入后端执行器（单测 mock 用），默认走 POST /api/sessions/:id/slash */
  executeRemoteSlash?: (sessionId: string, script: string, pipe?: string) => Promise<SlashExecResult>;
}

const BACKEND_STSCRIPT_CMDS = new Set([
  'setvar', 'getvar', 'addvar', 'incvar', 'decvar', 'flushvar',
  'setglobalvar', 'getglobalvar', 'addglobalvar', 'incglobalvar', 'decglobalvar', 'flushglobalvar',
  'let', 'var', 'if', 'while', 'times', 'for', 'return', 'break',
  'calc', 'add', 'sub', 'mul', 'div', 'mod', 'max', 'min', 'round',
  'len', 'trim', 'split', 'join', 're', 'replace', 'slice', 'test', 'fuzzy',
]);

const AUDIO_CMDS = new Set([
  'audioplay', 'audiopause', 'audioselect', 'audioenable', 'audiomode', 'audioimport',
]);

function hasControlFlowBlock(cmd: string): boolean {
  return /\{\|[\s\S]*\|\}/.test(cmd) || /(?:^|\|\s*)\/(?:if|while|times|for)\b/i.test(cmd);
}

function parseNamedArg(raw: string, key: string): string | null {
  const re = new RegExp(`(?:^|\\s)${key}=(?:"([^"]*)"|'([^']*)'|(\\S+))`, 'i');
  const m = re.exec(raw);
  return m ? (m[1] ?? m[2] ?? m[3] ?? '') : null;
}

function parseEventArgs(rest: string): { name: string; args: unknown[] } {
  const trimmed = rest.trim();
  if (!trimmed) return { name: '', args: [] };
  const tokens: string[] = [];
  const re = /"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|(\S+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(trimmed)) !== null) {
    tokens.push(m[1] ?? m[2] ?? m[3] ?? '');
  }
  const name = tokens[0] ?? '';
  const args = tokens.slice(1).map((tok) => {
    if (tok === 'true') return true;
    if (tok === 'false') return false;
    if (tok === 'null') return null;
    if (/^-?\d+(?:\.\d+)?$/.test(tok)) return Number(tok);
    if ((tok.startsWith('{') && tok.endsWith('}')) || (tok.startsWith('[') && tok.endsWith(']'))) {
      try {
        return JSON.parse(tok) as unknown;
      } catch {
        return tok;
      }
    }
    return tok;
  });
  return { name, args };
}

function handleAudioSlash(cmd: string, rest: string): void {
  const ctrl = getAudioController();
  if (!ctrl) return;
  const rawType = (parseNamedArg(rest, 'type') ?? 'bgm').toLowerCase();
  const type: AudioChannelType = rawType === 'ambient' ? 'ambient' : 'bgm';
  const body = stripLeadingNamedArgs(rest);
  if (cmd === 'audioplay') {
    const playFlag = parseNamedArg(rest, 'play');
    if (playFlag === 'false') ctrl.pauseAudio(type);
    else ctrl.playAudio(type, body ? { url: body } : undefined);
  } else if (cmd === 'audiopause') {
    ctrl.pauseAudio(type);
  } else if (cmd === 'audioselect') {
    if (body) ctrl.playAudio(type, { url: body });
  } else if (cmd === 'audioenable') {
    const state = (parseNamedArg(rest, 'state') ?? body).toLowerCase();
    ctrl.setAudioSettings(type, { enabled: state !== 'false' && state !== '0' && state !== 'off' });
  } else if (cmd === 'audiomode') {
    const modeRaw = (parseNamedArg(rest, 'mode') ?? body).toLowerCase();
    const validModes: Array<AudioChannelSettings['mode']> = ['repeat_all', 'repeat_one', 'shuffle', 'play_one_and_stop'];
    const mode = validModes.find((m) => m === modeRaw);
    if (mode) ctrl.setAudioSettings(type, { mode });
  } else if (cmd === 'audioimport') {
    const urls = body
      .split(/[\r\n,]+/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((url) => ({ url }));
    if (urls.length > 0) ctrl.appendAudioList(type, urls);
  }
}

/**
 * 统一执行 STscript / TavernHelper slash 命令并返回规范化 `{ ok, pipe, outputs, ... }`。
 */
export async function executeTavernSlash(
  command: string,
  opts: TavernSlashBridgeOptions = {},
  initialPipe = '',
): Promise<SlashExecResult> {
  const trimmed = String(command ?? '').trim();
  if (!trimmed) {
    return { ok: false, pipe: '', outputs: [], error: 'MoriTavern 未实现该指令:(空)' };
  }

  const remoteExec = opts.executeRemoteSlash ?? executeSessionSlash;
  const emitEvent = (name: string, args: unknown[]): void => {
    if (!name) return;
    if (opts.onEmitEvent) opts.onEmitEvent(name, args);
    else broadcastCardEvent(name, ...args);
  };

  // 含大括号闭包或控制流的复合 STscript 直接委托后端会话求值
  if (hasControlFlowBlock(trimmed)) {
    const sid = opts.getSessionId?.() ?? null;
    if (!sid) {
      return { ok: true, pipe: initialPipe, outputs: [] };
    }
    try {
      const res = await remoteExec(sid, trimmed, initialPipe);
      if (Array.isArray(res.events)) {
        for (const ev of res.events) emitEvent(ev.name, Array.isArray(ev.args) ? ev.args : []);
      }
      if (res.variables_changed) {
        opts.onVariablesChanged?.({
          session_vars: res.session_vars,
          global_vars: res.global_vars,
        });
      }
      return {
        ok: res.ok !== false,
        pipe: String(res.pipe ?? ''),
        outputs: Array.isArray(res.outputs) ? res.outputs : [],
        events: res.events,
        variables_changed: res.variables_changed,
        session_vars: res.session_vars,
        global_vars: res.global_vars,
        error: res.error,
      };
    } catch (e) {
      return {
        ok: false,
        pipe: initialPipe,
        outputs: [],
        error: e instanceof Error ? e.message : String(e),
      };
    }
  }

  const segments = splitSlashPipeline(trimmed);
  if (segments.length === 0) {
    return { ok: false, pipe: '', outputs: [], error: 'MoriTavern 未实现该指令:(空)' };
  }

  let pipe = initialPipe;
  const outputs: string[] = [];
  const emittedEvents: Array<{ name: string; args: unknown[] }> = [];
  let variablesChanged = false;
  let lastSessionVars: Record<string, unknown> | undefined;
  let lastGlobalVars: Record<string, unknown> | undefined;
  let handledAny = false;
  let lastUnsupported = '';

  const greetings = opts.getGreetings?.() ?? [];
  const list = opts.getMessages?.() ?? [];
  let localPending = [...(opts.getPendingTexts?.() ?? [])];
  const syncPending = (next: string[]): void => {
    localPending = next;
    opts.setPendingTexts?.(next);
  };

  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    const cmdMatch = /^\/([a-z0-9_-]+)(?:\s+([\s\S]*))?$/i.exec(seg);
    if (!cmdMatch) continue;
    const cmd = cmdMatch[1].toLowerCase();
    const rest = (cmdMatch[2] ?? '').trim();

    if (cmd === 'swipes-go' || cmd === 'setswipe' || cmd === 'swipe' || cmd === 'swipes') {
      if (!opts.onSwitchGreeting) {
        return { ok: false, pipe, outputs, error: '当前界面不支持切换开场白' };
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
        pipe = String(targetIdx);
        handledAny = true;
      }
      continue;
    }

    if (cmd === 'send' || cmd === 'sendas') {
      const text = stripLeadingNamedArgs(rest) || pipe;
      if (text) {
        const hasLaterTrigger = segments.slice(i + 1).some((s) => /^\/(trigger|gen|generate|continue)\b/i.test(s));
        if (hasLaterTrigger) {
          syncPending([...localPending, text]);
        } else if (opts.onCardSend) {
          await opts.onCardSend(text);
        }
        pipe = text;
        outputs.push(text);
        handledAny = true;
      }
      continue;
    }

    if (cmd === 'setinput') {
      const text = rest || pipe;
      opts.onCardFill?.(text);
      pipe = text;
      handledAny = true;
      continue;
    }

    if (cmd === 'echo') {
      const severity = (parseNamedArg(rest, 'severity') ?? 'info').toLowerCase();
      const text = stripLeadingNamedArgs(rest) || pipe;
      if (text) {
        const level = severity === 'success' ? 'success' : severity === 'error' ? 'error' : 'info';
        showToast(text.slice(0, 200), level);
        pipe = text;
        outputs.push(text);
      }
      handledAny = true;
      continue;
    }

    if (cmd === 'event-emit') {
      const parsed = parseEventArgs(rest);
      if (parsed.name) {
        emitEvent(parsed.name, parsed.args);
        emittedEvents.push({ name: parsed.name, args: parsed.args });
        pipe = parsed.name;
      }
      handledAny = true;
      continue;
    }

    if (AUDIO_CMDS.has(cmd)) {
      handleAudioSlash(cmd, rest);
      handledAny = true;
      continue;
    }

    if (cmd === 'trigger' || cmd === 'gen' || cmd === 'generate' || cmd === 'continue') {
      if (cmd === 'continue' && opts.onContinue && localPending.length === 0) {
        await opts.onContinue();
        handledAny = true;
        continue;
      }
      const pending = localPending.join('\n');
      syncPending([]);
      if (!opts.onCardSend) {
        return { ok: false, pipe, outputs, error: '当前界面不支持从角色卡发起对话' };
      }
      if (pending) await opts.onCardSend(pending);
      handledAny = true;
      continue;
    }

    if (cmd === 'pass') {
      pipe = rest;
      handledAny = true;
      continue;
    }

    if (cmd === 'delay') {
      const ms = Math.min(Math.max(0, Number(rest) || 0), 5000);
      if (ms > 0) await new Promise((r) => setTimeout(r, ms));
      handledAny = true;
      continue;
    }

    if (BACKEND_STSCRIPT_CMDS.has(cmd)) {
      // 合并连续后端 STscript 段一次请求，保留 pipe 传递
      const batch = [seg];
      while (i + 1 < segments.length) {
        const nextM = /^\/([a-z0-9_-]+)(?:\s|$)/i.exec(segments[i + 1]);
        if (nextM && BACKEND_STSCRIPT_CMDS.has(nextM[1].toLowerCase())) {
          i += 1;
          batch.push(segments[i]);
        } else {
          break;
        }
      }
      const sid = opts.getSessionId?.() ?? null;
      if (sid) {
        try {
          const res = await remoteExec(sid, batch.join(' | '), pipe);
          pipe = String(res.pipe ?? '');
          if (Array.isArray(res.outputs)) outputs.push(...res.outputs);
          if (Array.isArray(res.events)) {
            for (const ev of res.events) {
              const args = Array.isArray(ev.args) ? ev.args : [];
              emitEvent(ev.name, args);
              emittedEvents.push({ name: ev.name, args });
            }
          }
          if (res.variables_changed) {
            variablesChanged = true;
            lastSessionVars = res.session_vars;
            lastGlobalVars = res.global_vars;
            opts.onVariablesChanged?.({
              session_vars: res.session_vars,
              global_vars: res.global_vars,
            });
          }
          if (res.ok === false && res.error) {
            return { ok: false, pipe, outputs, error: res.error };
          }
        } catch {
          // 离线/单测未挂载后端路由时静默降级不阻断后续 UI 管道
        }
      }
      handledAny = true;
      continue;
    }

    lastUnsupported = seg;
  }

  if (!handledAny && lastUnsupported) {
    return { ok: false, pipe: '', outputs: [], error: `MoriTavern 未实现该指令:${lastUnsupported}` };
  }

  return {
    ok: true,
    pipe,
    outputs,
    ...(emittedEvents.length > 0 ? { events: emittedEvents } : {}),
    ...(variablesChanged ? { variables_changed: true, session_vars: lastSessionVars, global_vars: lastGlobalVars } : {}),
  };
}

export function useTavernSlashBridge(opts: TavernSlashBridgeOptions = {}) {
  return {
    executeTavernSlash: (command: string, overrideOpts?: Partial<TavernSlashBridgeOptions>, initialPipe = '') =>
      executeTavernSlash(command, { ...opts, ...overrideOpts }, initialPipe),
  };
}
