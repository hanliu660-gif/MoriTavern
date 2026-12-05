// 解析群聊消息的独立发言人头像与署名（单人会话零开销直接回退宿主角色）。
export interface ResolvedMessageSpeaker {
  name: string;
  avatarUrl: string | null;
  isGroupSpeaker: boolean;
}

export function resolveMessageSpeaker(
  extra: Record<string, unknown> | undefined | null,
  fallbackName: string,
  fallbackAvatarUrl: string | null,
): ResolvedMessageSpeaker {
  if (!extra || typeof extra !== 'object') {
    return { name: fallbackName, avatarUrl: fallbackAvatarUrl, isGroupSpeaker: false };
  }
  const speakerName =
    typeof extra.speaker_name === 'string' && extra.speaker_name.trim()
      ? extra.speaker_name.trim()
      : null;
  if (!speakerName) {
    return { name: fallbackName, avatarUrl: fallbackAvatarUrl, isGroupSpeaker: false };
  }
  const speakerAvatarFile =
    typeof extra.speaker_avatar === 'string' && extra.speaker_avatar.trim()
      ? extra.speaker_avatar.trim()
      : null;
  return {
    name: speakerName,
    avatarUrl: speakerAvatarFile ? `/api/avatars/${encodeURIComponent(speakerAvatarFile)}` : null,
    isGroupSpeaker: true,
  };
}
