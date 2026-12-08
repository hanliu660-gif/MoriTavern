// 角色卡 API。后端契约见 server-rs/src/api/characters.rs:
//   GET /api/characters(列表)、GET/PUT/DELETE /api/characters/{id}、POST /api/characters/upload(multipart 上传)
import { request } from './client';
import { uploadForm } from './stream';
import type { CharacterRecord } from './types';

export async function listCharacters(): Promise<CharacterRecord[]> {
  const data = await request<{ characters: CharacterRecord[] }>('/characters');
  return data.characters;
}

export async function getCharacter(id: string): Promise<CharacterRecord> {
  return request(`/characters/${id}`);
}

export async function uploadCharacter(file: File): Promise<CharacterRecord> {
  return uploadForm<CharacterRecord>('/characters/upload', file);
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
  return request(`/characters/${id}`, { method: 'PUT', body: JSON.stringify(patch) });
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
