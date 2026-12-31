// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { executeTavernSlash } from './useTavernSlashBridge';
import { registerAudioController } from '../audioController';

describe('useTavernSlashBridge 统一 Slash 宿主桥', () => {
  it('直接执行 UI 指令（/send /setinput /trigger /swipes-go /echo /event-emit /audio*）', async () => {
    const sent: string[] = [];
    const filled: string[] = [];
    const switched: number[] = [];
    const events: Array<{ name: string; args: unknown[] }> = [];
    let pending: string[] = [];

    const audioMock = {
      playAudio: vi.fn(),
      pauseAudio: vi.fn(),
      getAudioList: vi.fn(() => []),
      replaceAudioList: vi.fn(),
      appendAudioList: vi.fn(),
      getAudioSettings: vi.fn(() => ({ enabled: true, mode: 'repeat_all' as const, muted: false, volume: 50 })),
      setAudioSettings: vi.fn(),
      getCurrentAudio: vi.fn(() => ({ src: '', title: '', playing: false, progress: 0 })),
    };
    registerAudioController(audioMock);

    try {
      const baseOpts = {
        getGreetings: () => ['g0', 'g1', 'g2'],
        getMessages: () => [{ role: 'assistant', content: 'g0' }],
        getPendingTexts: () => pending,
        setPendingTexts: (t: string[]) => { pending = t; },
        onCardSend: (t: string) => { sent.push(t); },
        onCardFill: (t: string) => { filled.push(t); },
        onSwitchGreeting: (i: number) => { switched.push(i); },
        onEmitEvent: (name: string, args: unknown[]) => { events.push({ name, args }); },
      };

      const r1 = await executeTavernSlash('/send name="A" 你好世界 | /trigger', baseOpts);
      expect(r1.ok).toBe(true);
      expect(sent).toEqual(['你好世界']);

      const r2 = await executeTavernSlash('/setinput 草稿文本', baseOpts);
      expect(r2.ok).toBe(true);
      expect(r2.pipe).toBe('草稿文本');
      expect(filled).toEqual(['草稿文本']);

      const r3 = await executeTavernSlash('/swipes-go 2', baseOpts);
      expect(r3.ok).toBe(true);
      expect(switched).toEqual([2]);

      const r4 = await executeTavernSlash('/event-emit hero_moved 10 true {"zone":"forest"}', baseOpts);
      expect(r4.ok).toBe(true);
      expect(events).toEqual([{ name: 'hero_moved', args: [10, true, { zone: 'forest' }] }]);

      const r5 = await executeTavernSlash('/audioplay type=bgm https://a.test/1.mp3 | /audiomode type=bgm shuffle', baseOpts);
      expect(r5.ok).toBe(true);
      expect(audioMock.playAudio).toHaveBeenCalledWith('bgm', { url: 'https://a.test/1.mp3' });
      expect(audioMock.setAudioSettings).toHaveBeenCalledWith('bgm', { mode: 'shuffle' });
    } finally {
      registerAudioController(null);
    }
  });

  it('将 STscript 变量与控制流指令委托给后端 POST /api/sessions/:id/slash 并返回真实 pipe', async () => {
    const events: Array<{ name: string; args: unknown[] }> = [];
    const varChanges: Array<Record<string, unknown>> = [];
    const executeRemoteSlash = vi.fn(async (sid: string, script: string, pipe?: string) => ({
      ok: true,
      pipe: `${sid}:${script}:${pipe ?? ''}:105`,
      outputs: ['105'],
      events: [{ name: 'st_custom', args: [105] }],
      variables_changed: true,
      session_vars: { hp: 105 },
    }));

    const res = await executeTavernSlash('/setvar key=hp 100 | /addvar key=hp 5 | /getvar hp', {
      getSessionId: () => 'sess-42',
      executeRemoteSlash,
      onEmitEvent: (name, args) => events.push({ name, args }),
      onVariablesChanged: (v) => varChanges.push(v),
    });

    expect(res.ok).toBe(true);
    expect(executeRemoteSlash).toHaveBeenCalledTimes(1);
    expect(executeRemoteSlash).toHaveBeenCalledWith('sess-42', '/setvar key=hp 100 | /addvar key=hp 5 | /getvar hp', '');
    expect(res.pipe).toContain('105');
    expect(events).toEqual([{ name: 'st_custom', args: [105] }]);
    expect(varChanges).toEqual([{ session_vars: { hp: 105 }, global_vars: undefined }]);

    // 控制流块整体委托后端
    const cfRes = await executeTavernSlash('/if left=1 rule=eq right=1 {: /pass yes :}', {
      getSessionId: () => 'sess-42',
      executeRemoteSlash,
    });
    expect(cfRes.ok).toBe(true);
    expect(executeRemoteSlash).toHaveBeenCalledTimes(2);
  });

  it('无会话的变量指令先提示建立会话，独立的开场白切换不受影响', async () => {
    const switched: number[] = [];
    const mixed = await executeTavernSlash('/setvar key=route 1 | /swipes-go 1', {
      getSessionId: () => null,
      onSwitchGreeting: (i) => { switched.push(i); },
    });
    expect(mixed.ok).toBe(false);
    expect(mixed.error).toMatch(/会话.*重试/);
    expect(switched).toEqual([]);
    const plain = await executeTavernSlash('/swipes-go 1', {
      getSessionId: () => null,
      onSwitchGreeting: (i) => { switched.push(i); },
    });
    expect(plain.ok).toBe(true);
    expect(switched).toEqual([1]);

    const bad = await executeTavernSlash('/totally-unknown-cmd foo');
    expect(bad.ok).toBe(false);
    expect(bad.error).toContain('未实现该指令');
  });
});

it('变量返回前切换会话，保留旧会话结果且中断后续命令', async () => {
  let current = 'a';
  const onCardFill = vi.fn();
  const onVariablesChanged = vi.fn();
  const onEmitEvent = vi.fn();
  const result = await executeTavernSlash('/setvar key=x 1 | /setinput 续写', {
    getSessionId: () => current,
    onCardFill, onVariablesChanged, onEmitEvent,
    executeRemoteSlash: async () => {
      current = 'b';
      return { ok: true, pipe: '', outputs: [], variables_changed: true, events: [{ name: 'event', args: [] }] };
    },
  });
  expect(result.ok).toBe(false);
  expect(onCardFill).not.toHaveBeenCalled();
  expect(onVariablesChanged).not.toHaveBeenCalled();
  expect(onEmitEvent).not.toHaveBeenCalled();
});

it('无会话时控制流不冒充成功，不发送事件或依赖变量的消息', async () => {
  const executeRemoteSlash = vi.fn();
  const onCardSend = vi.fn();
  const opts = { executeRemoteSlash, onCardSend, getSessionId: () => null };
  for (const command of ['/if left=1 right=1 {: /setvar key=x 2 :}', '/getvar x | /send']) {
    const result = await executeTavernSlash(command, opts);
    expect(result.ok).toBe(false);
    expect(result.error).toMatch(/会话.*重试/);
  }
  expect(executeRemoteSlash).not.toHaveBeenCalled();
  expect(onCardSend).not.toHaveBeenCalled();
});

it.each(['/getvar hp | /send 不应发送', '/if left=1 right=1 {: /getvar hp :}'])(
  '执行失败、回执缺失或失败回执夹带其他数据时不派发后续动作 %s', async script => {
    const executeRemoteSlash = vi.fn()
      .mockRejectedValueOnce(new Error('服务不可用'))
      .mockResolvedValueOnce({ ok: false, pipe: '错误', outputs: [], variables_changed: true,
        events: [{ name: 'changed' }] })
      .mockResolvedValueOnce({})
      .mockResolvedValueOnce({ ok: true, outputs: [] });
    const onCardSend = vi.fn();
    const onVariablesChanged = vi.fn();
    const onEmitEvent = vi.fn();
    for (let i = 0; i < 4; ++i) {
      const result = await executeTavernSlash(script, {
        getSessionId: () => 'a', executeRemoteSlash, onCardSend, onVariablesChanged, onEmitEvent,
      });
      expect(result.ok).toBe(false);
      expect(result.error).toBeTruthy();
    }
    expect(onCardSend).not.toHaveBeenCalled();
    expect(onVariablesChanged).not.toHaveBeenCalled();
    expect(onEmitEvent).not.toHaveBeenCalled();
  },
);

it.each([
  '/echo 前序 | /unknown | /send 不应发送',
  '/send 不应发送 | /unknown',
  '/pass 前序 | 非命令 | /trigger',
  '/setvar key=x 1 | /calc 100 | /send 不应发送',
])('混合脚本遇不支持的指令时不提交或触发消息 %s', async script => {
  const onCardSend = vi.fn();
  const executeRemoteSlash = vi.fn(async () => ({ ok: true, pipe: '', outputs: [] }));
  const result = await executeTavernSlash(script, {
    getSessionId: () => 'a', getPendingTexts: () => ['原暂存'], onCardSend, executeRemoteSlash,
  });
  expect(result.ok).toBe(false);
  expect(result.error).toContain('未实现该指令');
  expect(onCardSend).not.toHaveBeenCalled();
  expect(executeRemoteSlash).not.toHaveBeenCalled();
});

it('后端失败保留原暂存，重试只发送一次，失败轮次不遗留临时发送内容', async () => {
  let pending = ['原暂存'];
  const onCardSend = vi.fn();
  const opts = {
    getSessionId: () => 'a', onCardSend,
    getPendingTexts: () => pending, setPendingTexts: (texts: string[]) => { pending = texts; },
    executeRemoteSlash: vi.fn().mockRejectedValueOnce(new Error('服务不可用'))
      .mockResolvedValueOnce({ ok: true, pipe: '1', outputs: [] }),
  };
  const script = '/send 新内容 | /setvar key=hp 1 | /trigger';
  expect((await executeTavernSlash(script, opts)).ok).toBe(false);
  expect(pending).toEqual(['原暂存']);
  expect(onCardSend).not.toHaveBeenCalled();
  expect((await executeTavernSlash(script, opts)).ok).toBe(true);
  expect(onCardSend.mock.calls).toEqual([['原暂存\n新内容']]);
  expect(pending).toEqual([]);
});

it('切换会话或卡片失效即中止剩余 UI 命令', async () => {
  let current = true;
  const onCardSend = vi.fn();
  const res = await executeTavernSlash('/delay 1 | /send 文本', { isCurrent: () => current, onCardSend,
    getSessionId: () => 'a', getPendingTexts: () => { current = false; return []; } });
  expect(res.ok).toBe(false);
  expect(onCardSend).not.toHaveBeenCalled();
});

it('宿主未接入发送时不得清掉已暂存的内容', async () => {
  const setPendingTexts = vi.fn();
  for (const command of ['/trigger','/send 继续']) {
    const result = await executeTavernSlash(command, { getPendingTexts: () => ['已暂存'], setPendingTexts });
    expect(result.ok).toBe(false);
    expect(result.error).toContain('不支持');
  }
  expect(setPendingTexts).not.toHaveBeenCalled();
});

it('未受理的发送保留原暂存并停止后续命令，重试成功后再清除', async () => {
  let pending = ['原暂存'];
  const onCardFill = vi.fn();
  const onCardSend = vi.fn().mockRejectedValueOnce(new Error('未受理')).mockResolvedValueOnce(undefined);
  const opts = { onCardFill, onCardSend, getPendingTexts: () => pending,
    setPendingTexts: (texts: string[]) => { pending = texts; } };
  expect((await executeTavernSlash('/trigger | /setinput 不能写入', opts)).ok).toBe(false);
  expect(pending).toEqual(['原暂存']);
  expect(onCardFill).not.toHaveBeenCalled();
  expect((await executeTavernSlash('/trigger', opts)).ok).toBe(true);
  expect(onCardSend.mock.calls).toEqual([['原暂存'], ['原暂存']]);
  expect(pending).toEqual([]);
});

it('等待变量时新加入的暂存不会被旧快照覆盖或丢下', async () => {
  let pending = ['旧内容'];
  const onCardSend = vi.fn();
  const result = await executeTavernSlash('/getvar x | /trigger', {
    getSessionId: () => 's', getPendingTexts: () => pending, setPendingTexts: (texts) => { pending = texts; },
    onCardSend, executeRemoteSlash: async () => {
      pending = [...pending, '新增'];
      return { ok: true, pipe: '', outputs: [] };
    },
  });
  expect(result.ok).toBe(true);
  expect(onCardSend.mock.calls).toEqual([['旧内容']]);
  expect(pending).toEqual(['新增']);
});

it('开场索引非法时阻断后续发言', async () => {
  const onCardSend = vi.fn();
  const result = await executeTavernSlash('/swipes-go unknown | /send 不可发送', { onSwitchGreeting: vi.fn(), onCardSend });
  expect(result.ok).toBe(false);
  expect(onCardSend).not.toHaveBeenCalled();
});

it('重入会话时同值写入也携带完整变量，已有变更通知只在实际变化时触发', async () => {
  const apply = vi.fn();
  const onVariablesChanged = vi.fn();
  const beginVariableUpdate = vi.fn(() => apply);
  const executeRemoteSlash = vi.fn(async () => {
    expect(beginVariableUpdate).toHaveBeenCalledOnce();
    return { ok:true, pipe:'潮汐', outputs:[], variables_changed:false, session_vars:{ note:'潮汐' } };
  });
  const result = await executeTavernSlash('/setvar key=note 潮汐', {
    getSessionId: () => 's', executeRemoteSlash, onVariablesChanged, beginVariableUpdate,
  });
  expect(result.ok).toBe(true);
  expect(onVariablesChanged).not.toHaveBeenCalled();
  expect(apply).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({variables_changed:false, session_vars:{note:'潮汐'}}));
});
