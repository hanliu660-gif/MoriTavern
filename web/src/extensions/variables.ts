import { request } from '../api/client';
import { emitMvuEvent, MVU_EVENTS } from '../mvu/host';
import { enforceMvuSchemasOnVars } from '../mvu/schema';
import { unwrapStatTree, wrapStatTree } from '../mvu/unwrap';
import { computeDeltaData } from '../mvu/variables';
import { broadcastMvuUpdate } from '../utils/sandboxBroadcast';
import type { useAppStore } from '../store';
import { jsonBytes, legalKey, sessionData, storyCurrent, type StoryTarget } from './context';
import type { JsonValue } from './contract';

type Data = Record<string, unknown>;
function object(value: unknown): Data {
  if (value === undefined) return {};
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('变量快照有误，已停止写入。');
  return value as Data;
}

function snapshot(value: Data): Data {
  return JSON.parse(JSON.stringify(value));
}

export async function variableChange(
  app: ReturnType<typeof useAppStore>, ticket: StoryTarget, key: string, value: JsonValue,
  approve: (entry: string) => Promise<boolean>,
) {
  const sid = ticket.sessionId;
  if (!sid || !legalKey(key) || jsonBytes(value) > 65536) throw new Error('当前会话或变量名无效。');
  let index = app.messages.length - 1;
  while (index >= 0 && (app.messages[index].role !== 'assistant' || app.messages[index].id <= 0)) index--;
  const anchor = app.messages[index];
  if (!anchor || anchor.streaming) throw new Error('请先等角色回复，再保存剧情变量。');
  const source = object(anchor.extra.mvu);
  const expected = {
    characterId: ticket.characterId, messageId: anchor.id,
    statData: snapshot(object(source.stat_data)), displayData: snapshot(object(source.display_data)),
    sessionData: await sessionData(sid),
  };
  if (!storyCurrent(app, ticket)) throw new Error('会话已经切换。');
  const before = app.mvuVariables;
  const state = JSON.stringify(before);
  const stat = { ...expected.sessionData, ...expected.statData, ...snapshot(before.stat_data) };
  for (const [field, saved] of Object.entries(expected.sessionData)) {
    // Independent edits to this tree can otherwise be lost to an older message snapshot.
    if (JSON.stringify(unwrapStatTree(stat[field])) !== JSON.stringify(unwrapStatTree(saved))) {
      throw new Error('剧情变量与最新消息不同步，请重新载入会话。');
    }
  }
  const old = Object.hasOwn(stat, key) ? JSON.stringify(unwrapStatTree(stat[key])) : '尚未设置';
  const stat_data = { ...stat, [key]: wrapStatTree(value, stat[key]) };
  const display_data = { ...expected.displayData, ...snapshot(before.display_data), [key]: value };
  const next = { ...before, stat_data, display_data, delta_data: computeDeltaData(before.stat_data, stat_data, display_data) };
  enforceMvuSchemasOnVars(next, before);
  if (JSON.stringify(next.stat_data) !== JSON.stringify(stat_data)
      || JSON.stringify(unwrapStatTree(next.stat_data[key])) !== JSON.stringify(value)) {
    throw new Error('这项改动与角色卡的变量规则不一致。');
  }
  const data = { stat_data: next.stat_data, display_data };
  if (jsonBytes(data) > 256 * 1024) throw new Error('变量快照超过 256 KiB，未写入。');
  if (!await approve(['设置剧情变量 ' + key, '原值', old, '新值', JSON.stringify(value)].join('\n'))) return false;
  if (app.messages[index] !== anchor || JSON.stringify(before) !== state || app.mvuVariables !== before) {
    throw new Error('确认期间剧情已变化。');
  }
  const response = await request<{ ok: boolean }>('/variables', {
    method: 'PATCH', body: JSON.stringify({ scope: 'chat', session_id: sid, expected, data }),
  });
  if (!response?.ok) throw new Error('未能保存变量。');
  if (storyCurrent(app, ticket) && app.messages[index] === anchor && !app.chatUnavailable && app.mvuVariables === before) {
    anchor.extra = { ...anchor.extra, mvu: { ...source, ...data } };
    app.mvuVariables = next;
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
    broadcastMvuUpdate(next, before);
  }
  return true;
}
