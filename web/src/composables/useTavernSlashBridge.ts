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
  isCurrent?: () => boolean;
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
  beginVariableUpdate?: () => (vars: Pick<SlashExecResult, 'session_vars' | 'global_vars' | 'variables_changed'>) => void;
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
  'let', 'var', 'if', 'while', 'times', 'break', 'len', 'trim',
]);

const HOST_CMDS = new Set([
  'send', 'sendas', 'setinput', 'trigger', 'gen', 'generate', 'continue', 'swipes-go', 'setswipe',
  'swipe', 'swipes', 'pass', 'delay', 'echo', 'event-emit',
]);

const AUDIO_CMDS = new Set([
  'audioplay', 'audiopause', 'audioselect', 'audioenable', 'audiomode', 'audioimport',
]);

function hasControlFlowBlock(cmd: string): boolean {
  return /(?:^|\|\s*)\/(?:if|while|times)(?:\s|$)/i.test(cmd);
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
  try {
    return await runTavernSlash(command, opts, initialPipe);
  } catch (error) {
    return { ok: false, pipe: '', outputs: [], error: error instanceof Error && error.message ? error.message : '执行指令失败，请重试。' };
  }
}

async function runTavernSlash(
  command: string,
  opts: TavernSlashBridgeOptions,
  initialPipe: string,
): Promise<SlashExecResult> {
  const trimmed = String(command ?? '').trim();
  if (!trimmed) {
    return { ok: false, pipe: '', outputs: [], error: 'MoriTavern 未实现该指令:(空)' };
  }

  const owner = opts.getSessionId?.();
  const current = () => opts.getSessionId?.() === owner && (opts.isCurrent?.() ?? true);
  const cancelled = { ok: false, pipe: '', outputs: [], error: '会话已切换，指令已取消' };
  if (!current()) return cancelled;
  const requireSession = (): string => {
    if (!owner) {
      const message = '这条指令需要会话。请先为当前角色选择或新建会话，再重试。';
      showToast(message, 'error');
      throw new Error(message);
    }
    return owner;
  };
  const remoteExec = async (script: string, pipe: string): Promise<SlashExecResult> => {
    const request = opts.executeRemoteSlash ?? executeSessionSlash;
    const apply = opts.beginVariableUpdate?.();
    const result = await request(requireSession(), script, pipe);
    if (!current()) throw new Error(cancelled.error);
    if (result?.ok !== true || typeof result.pipe !== 'string' || !Array.isArray(result.outputs)) {
      throw new Error(result?.error || '指令执行未获确认，已停止后续操作。');
    }
    const values = { session_vars: result.session_vars, global_vars: result.global_vars };
    if (result.variables_changed) (apply ?? opts.onVariablesChanged)?.(values);
    else if (result.variables_changed === false) apply?.({ ...values, variables_changed: false });
    return result;
  };
  const emitEvent = (name: string, args: unknown[]): void => {
    if (!name) return;
    if (opts.onEmitEvent) opts.onEmitEvent(name, args);
    else broadcastCardEvent(name, ...args);
  };

  // 控制流连同闭包一次提交，避免把条件分支里的指令当成独立宿主动作。
  if (hasControlFlowBlock(trimmed)) {
    const res = await remoteExec(trimmed, initialPipe);
    for (const ev of res.events ?? []) {
      if (!current()) return cancelled;
      emitEvent(ev.name, Array.isArray(ev.args) ? ev.args : []);
    }
    if (!current()) return cancelled;
    return res;
  }

  const segments = splitSlashPipeline(trimmed);
  if (segments.length === 0) {
    return { ok: false, pipe: '', outputs: [], error: 'MoriTavern 未实现该指令:(空)' };
  }

  // 完整预检普通管道，避免先发出消息、切换开场后才发现后续命令不可执行。
  const commands = segments.map(seg => {
    const match = /^\/([a-z0-9_-]+)(?:\s+([\s\S]*))?$/i.exec(seg);
    const cmd = match?.[1].toLowerCase() ?? '';
    if (!BACKEND_STSCRIPT_CMDS.has(cmd) && !HOST_CMDS.has(cmd) && !AUDIO_CMDS.has(cmd)) {
      throw new Error(cmd ? 'MoriTavern 未实现该指令 /' + cmd : 'MoriTavern 未实现该指令，请检查管道格式。');
    }
    if (BACKEND_STSCRIPT_CMDS.has(cmd)) requireSession();
    if ((cmd === 'send' || cmd === 'sendas') && !opts.onCardSend) throw new Error('当前界面不支持从角色卡发起对话');
    if (cmd === 'setinput' && !opts.onCardFill) throw new Error('当前界面不支持填入草稿');
    return { cmd, rest: (match?.[2] ?? '').trim() };
  });

  let pipe = initialPipe;
  const outputs: string[] = [];
  const emittedEvents: Array<{ name: string; args: unknown[] }> = [];
  let variablesChanged = false;
  let lastSessionVars: Record<string, unknown> | undefined;
  let lastGlobalVars: Record<string, unknown> | undefined;

  const greetings = opts.getGreetings?.() ?? [];
  const list = opts.getMessages?.() ?? [];
  let reserved = [...(opts.getPendingTexts?.() ?? [])];
  let localPending = [...reserved];
  for (let i = 0; i < commands.length; i += 1) {
    if (!current()) return cancelled;
    const { cmd, rest } = commands[i];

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
      if (targetIdx === null) throw new Error('无法识别所选开场，请重新选择。');
      await opts.onSwitchGreeting(targetIdx);
      pipe = String(targetIdx);
      continue;
    }

    if (cmd === 'send' || cmd === 'sendas') {
      const text = stripLeadingNamedArgs(rest) || pipe;
      if (text) {
        const hasLaterTrigger = commands.slice(i + 1).some(next => ['trigger', 'gen', 'generate', 'continue'].includes(next.cmd));
        if (hasLaterTrigger) {
          // 仅本轮使用，在中间步骤失败时不把未发出的文字带入下一次触发。
          localPending.push(text);
        } else if (opts.onCardSend) {
          await opts.onCardSend(text);
        }
        pipe = text;
        outputs.push(text);
      }
      continue;
    }

    if (cmd === 'setinput') {
      const text = rest || pipe;
      opts.onCardFill?.(text);
      pipe = text;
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
      continue;
    }

    if (cmd === 'event-emit') {
      const parsed = parseEventArgs(rest);
      if (parsed.name) {
        emitEvent(parsed.name, parsed.args);
        emittedEvents.push({ name: parsed.name, args: parsed.args });
        pipe = parsed.name;
      }
      continue;
    }

    if (AUDIO_CMDS.has(cmd)) {
      handleAudioSlash(cmd, rest);
      continue;
    }

    if (cmd === 'trigger' || cmd === 'gen' || cmd === 'generate' || cmd === 'continue') {
      if (cmd === 'continue' && opts.onContinue && localPending.length === 0) {
        await opts.onContinue();
        continue;
      }
      const pending = localPending.join('\n');
      if (!opts.onCardSend) {
        return { ok: false, pipe, outputs, error: '当前界面不支持从角色卡发起对话' };
      }
      if (pending) {
        const active = opts.getPendingTexts?.() ?? [];
        if (!current()) return cancelled;
        if (reserved.some((line, j) => active[j] !== line)) throw new Error('暂存内容已变化，请核对后重试。');
        // 只取走这一轮开始时的暂存。变量等待期间新增的内容留给下一轮。
        if (reserved.length) opts.setPendingTexts?.(active.slice(reserved.length));
        try {
          await opts.onCardSend(pending);
        } catch (error) {
          if (current() && reserved.length) opts.setPendingTexts?.([...reserved, ...(opts.getPendingTexts?.() ?? [])]);
          throw error;
        }
        reserved = [];
        localPending = [];
      }
      continue;
    }

    if (cmd === 'pass') {
      pipe = rest;
      continue;
    }

    if (cmd === 'delay') {
      const ms = Math.min(Math.max(0, Number(rest) || 0), 5000);
      if (ms > 0) await new Promise((r) => setTimeout(r, ms));
      continue;
    }

    if (BACKEND_STSCRIPT_CMDS.has(cmd)) {
      // 合并连续后端 STscript 段一次请求，保留 pipe 传递
      const start = i;
      while (i + 1 < commands.length && BACKEND_STSCRIPT_CMDS.has(commands[i + 1].cmd)) i += 1;
      const batch = segments.slice(start, i + 1).map(part => part.replaceAll('|', '\\|')).join(' | ');
      const res = await remoteExec(batch, pipe);
      pipe = res.pipe;
      outputs.push(...res.outputs);
      for (const ev of res.events ?? []) {
        if (!current()) return cancelled;
        const args = Array.isArray(ev.args) ? ev.args : [];
        emitEvent(ev.name, args);
        emittedEvents.push({ name: ev.name, args });
      }
      if (!current()) return cancelled;
      if (res.variables_changed) {
        variablesChanged = true;
        lastSessionVars = res.session_vars;
        lastGlobalVars = res.global_vars;
      }
    }
  }

  if (!current()) return cancelled;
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
      executeTavernSlash(command, {
        ...opts, ...overrideOpts,
        isCurrent: () => (opts.isCurrent?.() ?? true) && (overrideOpts?.isCurrent?.() ?? true),
      }, initialPipe),
  };
}
