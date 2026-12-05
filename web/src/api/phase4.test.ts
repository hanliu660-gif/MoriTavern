import { describe, expect, it, vi } from 'vitest';
import {
  commentPhoneMoment,
  createGroupChat,
  deleteGroupChat,
  deletePhoneItem,
  generatePhoneDiary,
  generatePhoneMoment,
  generatePhoneTheater,
  getPhoneSimConfig,
  getSessionGroupChat,
  getSessionPhoneData,
  listGroupChats,
  savePhoneSimConfig,
  setGroupNextSpeaker,
  togglePhoneMomentLike,
  updateGroupChat,
} from './phase4';

const mockRequest = vi.fn().mockResolvedValue({
  ok: true,
  groups: [],
  group: null,
  members: [],
  removed: true,
  config: { enabled: true, connection_id: '', model_override: '', inject_moments_into_chat: false },
  data: { moments: [], diaries: [], theaters: [] },
});

vi.mock('./client', () => ({
  request: (...args: unknown[]) => mockRequest(...args),
}));

describe('api/phase4', () => {
  it('调用群聊与剧情小手机全部 API 端点', async () => {
    await listGroupChats();
    await createGroupChat({ name: '茶话会', member_ids: ['c1', 'c2'], strategy: 'natural' });
    await getSessionGroupChat('s1');
    await updateGroupChat('s1', { name: '茶话会', member_ids: ['c1', 'c2'], strategy: 'round_robin', muted_ids: [] });
    await setGroupNextSpeaker('s1', 'c2');
    await deleteGroupChat('s1');

    await getPhoneSimConfig();
    await savePhoneSimConfig({ enabled: true, connection_id: '', model_override: '', inject_moments_into_chat: true });
    await getSessionPhoneData('s1');
    await generatePhoneMoment('s1');
    await togglePhoneMomentLike('s1', 'm1');
    await commentPhoneMoment('s1', 'm1', '赞一个');
    await generatePhoneDiary('s1');
    await generatePhoneTheater('s1', '雨夜独处');
    await deletePhoneItem('s1', 'moment', 'm1');

    expect(mockRequest).toHaveBeenCalledWith('/group-chat');
    expect(mockRequest).toHaveBeenCalledWith('/phone-sim/session/s1/theater', expect.objectContaining({ method: 'POST' }));
  });
});
