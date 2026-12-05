import { describe, expect, it } from 'vitest';
import { resolveMessageSpeaker } from './groupSpeaker';

describe('resolveMessageSpeaker', () => {
  it('群聊消息优先使用 speaker_name 与 speaker_avatar，单人消息回退原角色', () => {
    const group = resolveMessageSpeaker(
      { speaker_name: '苏天晴', speaker_avatar: 'tianqing.png' },
      '矢车菊',
      '/api/avatars/yacheju.png',
    );
    expect(group).toEqual({
      name: '苏天晴',
      avatarUrl: '/api/avatars/tianqing.png',
      isGroupSpeaker: true,
    });

    const solo = resolveMessageSpeaker({}, '矢车菊', '/api/avatars/yacheju.png');
    expect(solo).toEqual({
      name: '矢车菊',
      avatarUrl: '/api/avatars/yacheju.png',
      isGroupSpeaker: false,
    });
  });
});
