// 远程资源卡片宿主共享类型、限流常量与纯辅助函数（自 composables/useResourceFrames.ts 拆分）。
import type { Ref } from 'vue';
import { libraryScopedKey } from '../libraryScope';
import { authorizedFetch, BASE } from '../api/client';
import type { CharacterRecord, RegexScript } from '../api/types';
import type { TavernRuntimeSnapshot } from '../utils/tavernRuntimeTypes';
import type { TavernRuntimeHub } from './useTavernRuntimeHub';

/** FE-5 C(2026-10-06 R1 裁决):TavernHelper.generate 的节流与上限 */
export const TAVERN_CALL_WINDOW_MS = 60_000;
export const TAVERN_CALL_WINDOW_MAX = 6;
export const TAVERN_CALL_TOTAL_MAX = 120;
export const TAVERN_CALL_THROTTLED = '资源页生成调用过于频繁(已限流)';

export interface UseResourceFramesOptions {
  scrollArea: Ref<HTMLElement | null>;
  currentCharacter: Ref<CharacterRecord | null>;
  currentCharacterId: Ref<string | null>;
  sessionId?: Ref<string | null>;
  mvuVariables?: Ref<MvuVarsSnapshot | null>;
  onMvuReplace?: (data: MvuVarsSnapshot) => void;
  messages?: Ref<Array<{ id: string | number; role: string; content: string }>>;
  userName?: Ref<string>;
  onCardSend?: (text: string) => void;
  onCardFill?: (text: string) => void;
  onSwitchGreeting?: (greetingIndex: number) => void | Promise<void>;
  onUpdateMessage?: (messageId: number, content: string) => void | Promise<void>;
  onContinue?: () => void | Promise<void>;
  /** 统一运行时中枢（跨帧事件/同步增量/host-style/slash 桥） */
  runtimeHub?: TavernRuntimeHub;
  /** 由 L3(ChatWindow) 注入的 compatScript 懒构建器，避免 L2 反向依赖 L3 sandbox */
  buildCompatScript?: (snapshot: TavernRuntimeSnapshot, nonce: string) => Promise<string> | string;
  onSaveGlobalRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  onSaveCharacterRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  onSavePresetRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  /** 脚本通过 TavernHelper.replacePreset / loadPreset 修改预设并落库后刷新宿主状态 */
  onPresetSwitches?: (entry: ResourceEntry, request: unknown) => Promise<boolean>;
  onPresetChanged?: () => Promise<void> | void;
}

/** MVU 变量树快照(stat_data 为用户可见状态,display_data 为展示层,含 delta_data/schema/initialized_lorebooks) */
export interface MvuVarsSnapshot {
  stat_data: Record<string, unknown>;
  display_data: Record<string, unknown>;
  delta_data?: Record<string, unknown>;
  schema?: Record<string, unknown>;
  initialized_lorebooks?: Record<string, unknown[]>;
}

export interface ResourceEntry {
  url: string;
  nonce: string;
  frame: HTMLIFrameElement;
  inlineNonce?: string;
  pendingCardTexts?: string[];
  /** 绑定到挂载时的角色和会话。切换、卸载后不可恢复。 */
  isCurrent?: () => boolean;
  booted: boolean;
  attempts: number;
  repairs: number;
  callStamps: number[];
  callCount: number;
}

/** iframe srcdoc 注入用:HTML 属性转义(资源页原文仅作 srcdoc 字符串,不拼接进本页面) */
export function escapeAttr(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

const CALL_LOG_KEY = libraryScopedKey('kedai.tavern-call-log');
export function readTavernCalls(): unknown[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(CALL_LOG_KEY) ?? '[]');
    return Array.isArray(value) ? value : [];
  } catch {
    return [];
  }
}

/** 资源页 RPC 诊断日志(环形保留 20 条,localStorage) */
export function logTavernCall(entry: Record<string, unknown>): void {
  try {
    const log = readTavernCalls();
    log.push({ t: Date.now(), ...entry });
    localStorage.setItem(CALL_LOG_KEY, JSON.stringify(log.slice(-20)));
  } catch {
    /* 忽略(隐私模式/配额满) */
  }
}

/** 轻量运行态遥测上报给本机诊断环（仅限异常与 RPC 失败，绝不上报正文或凭据） */
export function reportFrameTelemetry(payload: { kind: string; message: string; method?: string; ok?: boolean }): void {
  if (typeof window === 'undefined' || !window.location?.protocol?.startsWith('http')) return;
  try {
    void authorizedFetch(
      `${BASE}/diagnostics/frame-telemetry`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      },
      false,
    ).catch(() => undefined);
  } catch {
    /* 诊断上报失败静默忽略 */
  }
}

/** 把可能带 Vue 代理/循环引用的对象转成可结构化克隆的纯数据 */
export function sanitizePlaneObject(input: unknown): Record<string, unknown> {
  if (!input || typeof input !== 'object') return {};
  const parsed: unknown = JSON.parse(JSON.stringify(input));
  return parsed && typeof parsed === 'object' ? (parsed as Record<string, unknown>) : {};
}

/** 从当前角色卡提取开场白数组(0 = first_mes, 1..N = 非空 alternate_greetings) */
export function characterGreetingsOf(ch: CharacterRecord | null): string[] {
  if (!ch) return [];
  const list: string[] = [];
  if (ch.first_mes?.trim()) list.push(ch.first_mes);
  for (const g of ch.alternate_greetings ?? []) {
    if (g.trim()) list.push(g);
  }
  return list;
}

/** 按未转义的 `|` 切分 STScript 管道斜杠指令 */
export function splitSlashPipeline(raw: string): string[] {
  const parts: string[] = [];
  let buf = '';
  for (let i = 0; i < raw.length; i += 1) {
    const c = raw[i];
    if (c === '\\' && raw[i + 1] === '|') {
      buf += '|';
      i += 1;
      continue;
    }
    if (c === '|') {
      const t = buf.trim();
      if (t) parts.push(t);
      buf = '';
      continue;
    }
    buf += c;
  }
  const tail = buf.trim();
  if (tail) parts.push(tail);
  return parts;
}

/** 剥除 /send /sendas 开头可选命名参数(name=... / at=... / compact=...)取出正文 */
export function stripLeadingNamedArgs(raw: string): string {
  let s = raw.trim();
  while (s.length > 0) {
    const m = /^[a-z_][a-z0-9_-]*=(?:"[^"]*"|'[^']*'|\S+)\s*/i.exec(s);
    if (!m) break;
    s = s.slice(m[0].length);
  }
  return s.trim();
}
