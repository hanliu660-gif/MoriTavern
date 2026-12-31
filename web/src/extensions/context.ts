import { request } from '../api/client';
import { listMemories } from '../api/memory';
import { getCharacterWorldEntries, getWorldBookEntries, listWorldBooks } from '../api/worldbooks';
import type { CharacterRecord, SessionInfo, WorldBookEntry } from '../api/types';
import type { UiMessage } from '../sseReducer';
import { unwrapStatTree } from '../mvu/unwrap';
import type { Capability, HostContext, JsonValue, StoryEntry, StoryMessage } from './contract';

export interface StoryState {
  chatRevision: number;
  chatUnavailable: boolean;
  generating: boolean;
  currentCharacterId: string | null;
  currentSessionId: string | null;
  currentCharacter?: Pick<CharacterRecord, 'id' | 'chara_name' | 'name' | 'description' | 'first_mes'> | null;
  sessions: Pick<SessionInfo, 'id' | 'character_id' | 'title'>[];
  messages: UiMessage[];
}

export interface StoryTarget {
  revision: number;
  characterId: string | null;
  sessionId: string | null;
}

export function captureStory(state: StoryState): StoryTarget {
  return { characterId: state.currentCharacterId, sessionId: state.currentSessionId, revision: state.chatRevision };
}

export function storyCurrent(state: StoryState, target: StoryTarget): boolean {
  return state.currentCharacterId === target.characterId && state.currentSessionId === target.sessionId
    && state.chatRevision === target.revision;
}

export function activeSession(state: StoryState, t: StoryTarget) {
  if (!storyCurrent(state, t) || state.chatUnavailable || !t.characterId || !t.sessionId) return;
  return state.sessions.find(s => s.id === t.sessionId && s.character_id === t.characterId);
}

const K = 1024;
const encoder = new TextEncoder();
export function jsonBytes(item: unknown) {
  return encoder.encode(JSON.stringify(item)).length;
}

function fit(value: string, limit: number): string {
  if (value.length <= limit && jsonBytes(value) <= limit) return value;
  let low = 0;
  let high = Math.min(value.length, limit);
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    if (jsonBytes(value.slice(0, mid)) + 3 <= limit) low = mid;
    else high = mid - 1;
  }
  if (low && /[\ud800-\udbff]/.test(value[low - 1])) --low;
  return value.slice(0, low) + '…';
}

function visibleMessages(rows: UiMessage[], space: number): StoryMessage[] {
  const messages: StoryMessage[] = [];
  for (let index = rows.length - 1; index >= 0 && messages.length < 100 && space > 256; index--) {
    const row = rows[index];
    if (!Number.isSafeInteger(row.id) || row.id <= 0 || row.streaming) continue;
    const item = { id: row.id, role: row.role, content: fit(row.content, space - 128) };
    messages.push(item);
    space -= jsonBytes(item) + 1;
  }
  return messages.reverse();
}

function takeRows<T>(rows: T[], budget: number): T[] {
  const kept: T[] = [];
  for (const row of rows) {
    const cost = jsonBytes(row) + 1;
    if (cost > budget) continue;
    kept.push(row);
    budget -= cost;
    if (kept.length >= 256 || budget < 32) break;
  }
  return kept;
}

export interface BoundEntry {
  book: string | null;
  original: WorldBookEntry;
  item: StoryEntry;
}
export async function boundEntries(characterId: string): Promise<BoundEntry[]> {
  const [embedded, books] = await Promise.all([getCharacterWorldEntries(characterId), listWorldBooks()]);
  const ids = books.filter(b => b.enabled && b.character_id === characterId && b.source !== 'character_card')
    .slice(0, 8).map(b => b.id);
  const chapters = await Promise.all(ids.map(async book => ({ book, rows: await getWorldBookEntries(book) })));
  return [{ book: null, rows: embedded }, ...chapters].flatMap(({ book, rows }) =>
    rows.filter(row => row.enabled).map(original => ({
      book, original,
      item: {
        id: (book === null ? 'card:' : 'book:' + book + ':') + original.id,
        title: original.comment, content: original.content,
      },
    })));
}

export async function sessionData(sessionId: string) {
  const response = await request<{ data: Record<string, JsonValue> }>(
    '/variables?scope=chat&strict=true&session_id=' + encodeURIComponent(sessionId), { cache: 'no-store' });
  if (!response?.data || Array.isArray(response.data) || typeof response.data !== 'object') {
    throw new Error('未能读取当前会话的变量。');
  }
  return response.data;
}

const reserved = new Set(['constructor', 'prototype', '__proto__']);
function safeVariable(value: JsonValue, depth: number): boolean {
  if (depth > 32) return false;
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
  if (typeof value === 'number') return Number.isFinite(value) && (!Number.isInteger(value) || Number.isSafeInteger(value));
  if (typeof value !== 'object') return false;
  return Object.entries(value).every(([key, sub]) => !reserved.has(key) && !key.includes('\x00') && safeVariable(sub, depth + 1));
}
export function legalKey(key: string): boolean {
  return /^[A-Za-z][A-Za-z0-9_.-]{0,63}$/.test(key) && !reserved.has(key);
}
export function readableVars(data: Record<string, JsonValue>) {
  const result: Record<string, JsonValue> = Object.create(null);
  let remaining = 32 * K;
  for (const [key, value] of Object.entries(data)) {
    if (!legalKey(key) || !safeVariable(value, 1)) continue;
    const cost = jsonBytes({ [key]: value });
    if (cost > remaining) continue;
    result[key] = unwrapStatTree(value) as JsonValue;
    remaining -= cost;
  }
  return result;
}

export async function collectContext(
  state: StoryState, target: StoryTarget, grants: Capability[], appearance: HostContext['appearance'],
): Promise<HostContext> {
  const context: HostContext = { appearance };
  const session = activeSession(state, target);
  const c = state.currentCharacter;
  const cid = c && c.id === target.characterId && !state.chatUnavailable ? c.id : null;
  if (grants.includes('character.read') && cid && c) {
    context.character = {
      id: cid, name: fit(c.chara_name || c.name, 512), description: fit(c.description, 20 * K),
      firstMes: fit(c.first_mes ?? '', 12 * K),
    };
  }
  await Promise.all([
    grants.includes('worldbook.read') && cid && boundEntries(cid).then(rows => {
      context.entries = takeRows(rows.map(r => r.item), 40 * K);
    }),
    grants.includes('memory.read') && cid && listMemories(cid).then(rows => {
      context.memories = takeRows(rows.filter(row => row.character_id === cid)
        .map(({ id, content }) => ({ id: String(id), content })), 32 * K);
    }),
    grants.includes('variables.read') && session && sessionData(session.id).then(data => {
      context.variables = readableVars(data);
    }),
  ]);
  if (!storyCurrent(state, target)) throw new Error('角色或会话已切换。');
  if (grants.includes('chat.read') && session && activeSession(state, target)) {
    context.session = { id: session.id, title: fit(session.title, 1024) };
    context.messages = visibleMessages(state.messages, 244 * K - jsonBytes(context));
  }
  if (jsonBytes(context) > 256 * K) throw new Error('插件可见的资料超过本次上限。');
  return context;
}
