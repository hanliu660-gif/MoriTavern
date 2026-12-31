import { describe, it, expect } from 'vitest';
import { connectionProbeSummary, probeFailure } from './connectionProbe';

describe('连接诊断', () => {
  const reply = { ok: true, models: ['alpha'], message: '测试样例' };

  it('模拟服务不宣称通过真实接口测试', () => {
    expect(connectionProbeSummary(reply, true)).toEqual({ kind: 'info', text: expect.stringContaining('模拟连接') });
  });

  it('旧服务的回退和无效模型列表不能通过检查', () => {
    for (const res of [{ ...reply, message: '模型列表无效，已回退当前模型' }, { ...reply, models: [' '] }]) {
      expect(connectionProbeSummary(res).kind).toBe('info');
    }
  });

  it('拒绝矛盾的成功回执与原始服务错误', () => {
    for (const res of [{ ...reply, authenticated: false }, { ...reply, endpoint_reachable: false }, { ...reply, http_status: 503 }]) {
      expect(connectionProbeSummary(res).kind).toBe('err');
    }
    expect(probeFailure(new Error('未知服务故障 / 此段文本不应展示')).text).not.toContain('不应展示');
    expect(probeFailure(new Error('HTTP 503')).text).toContain('503');
  });
});
