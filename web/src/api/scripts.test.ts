import { beforeEach, describe, expect, it, vi } from 'vitest';
import { getScriptTree, saveScriptTree, getScriptAuthorization, grantScriptAuthorization, revokeScriptAuthorization } from './scripts';
import * as client from './client';
import { resetApiTokenForTest } from './client';

describe('scripts API', () => {
  beforeEach(() => {
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  const tree = [
    {
      type: 'script' as const,
      enabled: true,
      name: '自动回复',
      id: 'a1',
      content: "console.log('hi')",
      data: { count: 1 },
    },
  ];

  it('GET global:不带 character_id,返回 trees 数组', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ scope: 'global', trees: tree }), { status: 200 }));

    const got = await getScriptTree('global');
    expect(got).toEqual(tree);
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/scripts/tree?scope=global');
  });

  it('GET character:携带 character_id', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ scope: 'character', trees: [] }), { status: 200 }));

    await getScriptTree('character', 'cid-1');
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/scripts/tree?scope=character&character_id=cid-1');
  });

  it('PUT:全量保存,body 携带 trees', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true }), { status: 200 }));

    await saveScriptTree(tree, 'character', 'cid-2');
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/scripts/tree?scope=character&character_id=cid-2');
    const init = req[1] as RequestInit;
    expect(init.method).toBe('PUT');
    expect(JSON.parse(String(init.body))).toEqual({ trees: tree });
  });

  it('PUT global:仅 scope,body 仍带 trees', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 't' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true }), { status: 200 }));

    await saveScriptTree(tree, 'global');
    const req = vi.mocked(globalThis.fetch).mock.calls[1];
    expect(String(req[0])).toBe('/api/scripts/tree?scope=global');
  });
});

describe('角色卡脚本授权回执', () => {
  beforeEach(() => { vi.restoreAllMocks(); });

  it('授权仅接受当前角色与所选版本的明确回执', async () => {
    const request = vi.spyOn(client, 'request');
    const generation = '00000000-1111-4000-8000-000000000001';
    const expected = { ok: true, character_id: 'card-a', script_hash: 'revision-a', script_authorization_generation: generation };
    for (const result of [
      null, {}, { ok: true }, { ...expected, ok: false }, { ...expected, script_authorization_generation: undefined },
      { ...expected, script_authorization_generation: '' },
      { ...expected, character_id: 'card-b' }, { ...expected, script_hash: 'revision-b' },
    ]) {
      request.mockResolvedValueOnce(result);
      await expect(grantScriptAuthorization('card-a', 'revision-a', generation)).rejects.toThrow('未确认');
    }
    request.mockResolvedValueOnce(expected);
    await expect(grantScriptAuthorization('card-a', 'revision-a', generation)).resolves.toBeUndefined();
    expect(request).toHaveBeenLastCalledWith('/script-authorizations', {
      method: 'PUT', body: JSON.stringify({ character_id: 'card-a', script_hash: 'revision-a', script_authorization_generation: generation }),
    });
  });

  it('授权状态必须明确给出执行状态、脚本版本和角色代次，原卡的空代次与空脚本仍合法', async () => {
    const request = vi.spyOn(client, 'request');
    const expected = { authorized: false, current_hash: '', script_authorization_generation: '' };
    for (const reply of [null, {}, { ...expected, script_authorization_generation: null },
      { ...expected, authorized: undefined }, { ...expected, current_hash: false }]) {
      request.mockResolvedValueOnce(reply);
      await expect(getScriptAuthorization('card-a')).rejects.toThrow('未确认');
    }
    request.mockResolvedValueOnce(expected);
    await expect(getScriptAuthorization('card-a')).resolves.toEqual(expected);
  });

  it('补偿撤销限定原角色代次，原库空字符串与主动撤销不传代次分开处理', async () => {
    const request = vi.spyOn(client, 'request').mockResolvedValue({ ok: true });
    for (const generation of [undefined, '', '00000000-1111-4000-8000-000000000001']) {
      await revokeScriptAuthorization('card-a', generation);
      const suffix = generation === undefined ? '' : '&script_authorization_generation=' + generation;
      expect(request).toHaveBeenLastCalledWith('/script-authorizations?character_id=card-a' + suffix, { method: 'DELETE' });
    }
  });

  it('撤销必须得到成功回执', async () => {
    const request = vi.spyOn(client, 'request');
    for (const result of [null, {}, { ok: false }, { ok: 'true' }]) {
      request.mockResolvedValueOnce(result);
      await expect(revokeScriptAuthorization('card-a')).rejects.toThrow('未确认');
    }
    request.mockResolvedValueOnce({ ok: true });
    await expect(revokeScriptAuthorization('card-a')).resolves.toBeUndefined();
  });
});
