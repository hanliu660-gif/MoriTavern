// Phase 4 API 客户端：4.1 多角色群聊 + 4.2 剧情联动小手机（朋友圈 / 内心日记 / 小剧场）。
import { request } from './client';

export type GroupStrategy = 'ensemble' | 'natural' | 'round_robin' | 'manual';
export type GroupGenerationMode = 'append_disabled' | 'append' | 'swap';

export interface GroupMemberView {
  id: string;
  name: string;
  chara_name: string;
  avatar_file: string | null;
  muted: boolean;
}

export interface GroupChatConfig {
  session_id: string;
  name: string;
  member_ids: string[];
  strategy: GroupStrategy;
  generation_mode?: GroupGenerationMode;
  next_speaker_id: string | null;
  last_speaker_id: string | null;
  muted_ids: string[];
  stage_prompt?: string;
  merge_worldbooks?: boolean;
  updated_at: string;
}

export interface GroupChatListItem extends GroupChatConfig {
  character_id: string;
  members: GroupMemberView[];
}

export interface PhoneSimConfig {
  enabled: boolean;
  connection_id: string;
  model_override: string;
  inject_moments_into_chat: boolean;
}

export interface MomentComment {
  id: string;
  author: string;
  is_user: boolean;
  content: string;
  created_at: string;
}

export interface PhoneMoment {
  id: string;
  author_name: string;
  author_avatar?: string | null;
  content: string;
  location: string;
  mood: string;
  liked_by_user: boolean;
  likes: string[];
  comments: MomentComment[];
  created_at: string;
}

export interface SecretDiaryEntry {
  id: string;
  author_name: string;
  title: string;
  mood: string;
  content: string;
  created_at: string;
}

export interface MiniTheaterEntry {
  id: string;
  theme: string;
  title: string;
  content: string;
  created_at: string;
}

export interface SessionPhoneData {
  moments: PhoneMoment[];
  diaries: SecretDiaryEntry[];
  theaters: MiniTheaterEntry[];
}

// ===== 4.1 多角色群聊 =====
export async function listGroupChats(): Promise<GroupChatListItem[]> {
  const res = await request<{ ok: boolean; groups: GroupChatListItem[] }>('/group-chat');
  return res.groups ?? [];
}

export async function createGroupChat(payload: {
  name: string;
  member_ids: string[];
  strategy: GroupStrategy;
  generation_mode?: GroupGenerationMode;
  muted_ids?: string[];
  greeting?: string;
  greeting_character_id?: string;
  stage_prompt?: string;
  merge_worldbooks?: boolean;
}): Promise<{
  session: { id: string; character_id: string; title: string };
  group: GroupChatConfig;
  members: GroupMemberView[];
}> {
  return request('/group-chat', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function getSessionGroupChat(
  sessionId: string,
): Promise<{ group: GroupChatConfig | null; members: GroupMemberView[] }> {
  const res = await request<{ ok: boolean; group: GroupChatConfig | null; members: GroupMemberView[] }>(
    `/group-chat/${encodeURIComponent(sessionId)}`,
  );
  return { group: res.group ?? null, members: res.members ?? [] };
}

export async function updateGroupChat(
  sessionId: string,
  payload: {
    name: string;
    member_ids: string[];
    strategy: GroupStrategy;
    generation_mode?: GroupGenerationMode;
    next_speaker_id?: string | null;
    muted_ids: string[];
    stage_prompt?: string;
    merge_worldbooks?: boolean;
  },
): Promise<{ group: GroupChatConfig; members: GroupMemberView[] }> {
  return request(`/group-chat/${encodeURIComponent(sessionId)}`, {
    method: 'PUT',
    body: JSON.stringify(payload),
  });
}

export async function setGroupNextSpeaker(
  sessionId: string,
  speakerId: string | null,
): Promise<{ group: GroupChatConfig; members: GroupMemberView[] }> {
  return request(`/group-chat/${encodeURIComponent(sessionId)}/next`, {
    method: 'POST',
    body: JSON.stringify({ speaker_id: speakerId }),
  });
}

export async function deleteGroupChat(
  sessionId: string,
  keepCharacterId?: string,
  deleteSession?: boolean,
): Promise<{ removed: boolean; session_deleted?: boolean; character_id?: string | null }> {
  const params = new URLSearchParams();
  if (keepCharacterId) params.set('keep_character_id', keepCharacterId);
  if (deleteSession) params.set('delete_session', 'true');
  const qs = params.toString() ? `?${params.toString()}` : '';
  const res = await request<{
    ok: boolean;
    removed: boolean;
    session_deleted?: boolean;
    character_id?: string | null;
  }>(`/group-chat/${encodeURIComponent(sessionId)}${qs}`, { method: 'DELETE' });
  return {
    removed: res.removed,
    session_deleted: res.session_deleted,
    character_id: res.character_id,
  };
}

// ===== 4.2 剧情联动小手机 =====
export async function getPhoneSimConfig(): Promise<PhoneSimConfig> {
  const res = await request<{ ok: boolean; config: PhoneSimConfig }>('/phone-sim/config');
  return res.config;
}

export async function savePhoneSimConfig(config: PhoneSimConfig): Promise<PhoneSimConfig> {
  const res = await request<{ ok: boolean; config: PhoneSimConfig }>('/phone-sim/config', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  return res.config;
}

export async function getSessionPhoneData(
  sessionId: string,
): Promise<{ config: PhoneSimConfig; data: SessionPhoneData }> {
  const res = await request<{ ok: boolean; config: PhoneSimConfig; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}`,
  );
  return { config: res.config, data: res.data };
}

export async function generatePhoneMoment(
  sessionId: string,
  characterId?: string,
): Promise<SessionPhoneData> {
  const res = await request<{ ok: boolean; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/moment`,
    { method: 'POST', body: JSON.stringify({ character_id: characterId || undefined }) },
  );
  return res.data;
}

export async function togglePhoneMomentLike(
  sessionId: string,
  momentId: string,
): Promise<SessionPhoneData> {
  const res = await request<{ ok: boolean; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/moment/${encodeURIComponent(momentId)}/like`,
    { method: 'POST', body: JSON.stringify({}) },
  );
  return res.data;
}

export async function commentPhoneMoment(
  sessionId: string,
  momentId: string,
  content: string,
): Promise<SessionPhoneData> {
  const res = await commentPhoneMomentWithMeta(sessionId, momentId, content);
  return res.data;
}

export async function commentPhoneMomentWithMeta(
  sessionId: string,
  momentId: string,
  content: string,
): Promise<{ data: SessionPhoneData; replyError: string | null }> {
  const res = await request<{ ok: boolean; data: SessionPhoneData; reply_error?: string | null }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/moment/${encodeURIComponent(momentId)}/comment`,
    { method: 'POST', body: JSON.stringify({ content }) },
  );
  return { data: res.data, replyError: res.reply_error ?? null };
}

export async function generatePhoneDiary(
  sessionId: string,
  characterId?: string,
): Promise<SessionPhoneData> {
  const res = await request<{ ok: boolean; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/diary`,
    { method: 'POST', body: JSON.stringify({ character_id: characterId || undefined }) },
  );
  return res.data;
}

export async function generatePhoneTheater(
  sessionId: string,
  theme: string,
  characterId?: string,
): Promise<SessionPhoneData> {
  const res = await request<{ ok: boolean; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/theater`,
    { method: 'POST', body: JSON.stringify({ theme, character_id: characterId || undefined }) },
  );
  return res.data;
}

export async function deletePhoneItem(
  sessionId: string,
  kind: 'moment' | 'diary' | 'theater',
  itemId: string,
): Promise<SessionPhoneData> {
  const res = await request<{ ok: boolean; data: SessionPhoneData }>(
    `/phone-sim/session/${encodeURIComponent(sessionId)}/item/${kind}/${encodeURIComponent(itemId)}`,
    { method: 'DELETE' },
  );
  return res.data;
}
