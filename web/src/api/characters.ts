// 角色卡 API。后端契约见 server-rs/src/api/characters.rs:
//   GET /api/characters(列表)、GET/PUT/DELETE /api/characters/{id}、POST /api/characters/upload(multipart 上传)
import { request } from './client';
import { readImportHeader } from '../utils/transferFiles';
import { uploadForm } from './stream';
import type { CharacterRecord } from './types';

function verifyCard(card: CharacterRecord & { ok?: boolean }, id?: string) {
  if (!card || (card.ok !== undefined && card.ok !== true)
    || typeof card.id !== 'string' || !card.id.trim() || (id !== undefined && card.id !== id)
    || typeof card.name !== 'string' || typeof card.chara_name !== 'string' || typeof card.description !== 'string'
    || (card.tags !== undefined && (!Array.isArray(card.tags) || !card.tags.every(t => typeof t === 'string')))) {
    throw new Error('角色资料不完整或与当前角色不符，请重新读取。');
  }
  return card;
}

export async function listCharacters(): Promise<CharacterRecord[]> {
  const data = await request<{ ok?: boolean; characters: CharacterRecord[] }>('/characters');
  if (!Array.isArray(data?.characters) || (data.ok !== undefined && data.ok !== true)) throw new Error('未能读取角色列表。');
  const ids = new Set<string>();
  for (const item of data.characters) {
    const { id } = verifyCard(item);
    if (ids.has(id)) throw new Error('角色标识重复，请重新读取。');
    ids.add(id);
  }
  return data.characters;
}

export async function getCharacter(id: string): Promise<CharacterRecord> {
  return verifyCard(await request<CharacterRecord>('/characters/' + encodeURIComponent(id)), id);
}

export async function uploadCharacter(file: File): Promise<CharacterRecord> {
  await readImportHeader(file);
  return verifyCard(await uploadForm<CharacterRecord>('/characters/upload', file));
}

export async function updateCharacter(
  id: string,
  patch: {
    chara_name?: string;
    description?: string;
    first_mes?: string;
    alternate_greetings?: string[];
    tags?: string[];
  },
): Promise<CharacterRecord> {
  return verifyCard(await request<CharacterRecord>('/characters/' + encodeURIComponent(id), {
    method: 'PUT', body: JSON.stringify(patch),
  }), id);
}

export async function deleteCharacter(id: string): Promise<void> {
  await request<void>(`/characters/${id}`, { method: 'DELETE' });
}

export interface ExtractCandidate {
  name: string;
  preview: string;
  source_entries: number;
  char_len: number;
}

export async function getCharacterExtractCandidates(id: string): Promise<{
  source_name: string;
  candidates: ExtractCandidate[];
}> {
  const res = await request<{ ok: boolean; source_name: string; candidates: ExtractCandidate[] }>(
    `/characters/${encodeURIComponent(id)}/extract-candidates`,
  );
  return { source_name: res.source_name, candidates: res.candidates ?? [] };
}

export async function extractSingleCharacter(
  id: string,
  payload: { target_name: string; inherit_avatar?: boolean },
): Promise<{ character: CharacterRecord }> {
  return request<{ ok: boolean; character: CharacterRecord }>(
    `/characters/${encodeURIComponent(id)}/extract-single`,
    { method: 'POST', body: JSON.stringify(payload) },
  );
}
