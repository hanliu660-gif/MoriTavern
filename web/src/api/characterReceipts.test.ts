import { describe, expect, it, vi } from 'vitest';
import { request } from './client';
import { uploadForm } from './stream';
import { uploadCharacter, listCharacters, getCharacter, updateCharacter } from './characters';
import { getCharacterBookshelf } from './phase3';
import { getCharacterOverview } from './characterHub';

vi.mock('./stream', () => ({ uploadForm: vi.fn() }));
vi.mock('./client', () => ({ BASE: '/api', request: vi.fn(), authorizedFetch: vi.fn() }));

const card = { id: 'a', chara_name: '远山', name: '原卡', description: '', tags: ['晴'] };
const stat = { character_id: 'a', session_count: 1, message_count: 2, total_chars: 3, tags: ['晴'] };
const overview = { character_id: 'a', stats: {}, sessions: [], tags: [] };
const next = (value: unknown) => vi.mocked(request).mockResolvedValueOnce(value);
describe('角色响应完整性', () => {
  it('区分读取失败与空列表', async () => {
    for (const body of [{ ok: false, characters: [] }, { characters: [{}] }, { characters: [card, card] }, {}]) {
      next(body);
      await expect(listCharacters()).rejects.toThrow();
    }
    next({ characters: [] });
    await expect(listCharacters()).resolves.toEqual([]);
  });
  it('书架缺项、失效及类型有误时可重试', async () => {
    for (const body of [{ ok: false, stats: [] }, { ok: true }, { ok: true, stats: [stat, stat] },
      { ok: true, stats: [{ ...stat, tags: [1] }] }]) {
      next(body);
      await expect(getCharacterBookshelf()).rejects.toThrow();
    }
    next({ ok: true, stats: [] });
    await expect(getCharacterBookshelf()).resolves.toEqual([]);
  });
  it('档案拒绝失败和其他角色的统计', async () => {
    for (const body of [{ ok: false, overview }, { ok: true, overview: { ...overview, character_id: 'b' } },
      { ok: true, overview: { ...overview, sessions: null } }]) {
      next(body);
      await expect(getCharacterOverview('a')).rejects.toThrow();
    }
    next({ ok: true, overview });
    await expect(getCharacterOverview('a')).resolves.toEqual(overview);
  });
  it('详情和保存都拒绝错位对象与未成功回执', async () => {
    for (const response of [{ ...card, id: 'b' }, { ...card, ok: false }, { id: 'a' }, { ...card, tags: [false] }]) {
      next(response);
      await expect(updateCharacter('a', { tags: [] })).rejects.toThrow();
      next(response);
      await expect(getCharacter('a')).rejects.toThrow();
    }
    next(card);
    await expect(updateCharacter('a', { tags: ['晴'] })).resolves.toEqual(card);
  });
});

describe('角色卡本地文件预检', () => {
  it('空文件、保存的网页及不可读取的附件不提交', async () => {
    const blocked = new File(['private'], 'inaccessible.png');
    vi.spyOn(blocked, 'slice').mockImplementation(() => { throw new Error('private local location'); });
    await expect(uploadCharacter(blocked)).rejects.toThrow(/重新选择/);
    await expect(uploadCharacter(new File([], 'card.png'))).rejects.toThrow(/文件是空的/);
    await expect(uploadCharacter(new File(['  <HTML><body>login'], 'card.json'))).rejects.toThrow(/网页/);
    expect(uploadForm).not.toHaveBeenCalled();
  });

  it('内容包含网页模板的真实卡可以提交，服务必须返回完整角色信息', async () => {
    const file = new File([JSON.stringify({ name: '远山', description: '<html>example</html>' })], '人物.json');
    vi.mocked(uploadForm).mockResolvedValueOnce(card).mockResolvedValueOnce({ ok: true });
    await expect(uploadCharacter(file)).resolves.toEqual(card);
    expect(uploadForm).toHaveBeenCalledWith('/characters/upload', file);
    await expect(uploadCharacter(file)).rejects.toThrow(/角色资料/);
  });
});
