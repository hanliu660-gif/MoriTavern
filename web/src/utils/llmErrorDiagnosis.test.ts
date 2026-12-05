import { describe, expect, it } from 'vitest';
import { diagnoseLlmError, hasAntiTruncPrefix } from './llmErrorDiagnosis';

describe('llmErrorDiagnosis', () => {
  it('diagnoses anti-truncation prefix conflict on 499/502', () => {
    expect(hasAntiTruncPrefix('抗截断-pg-gemini-4-argon')).toBe(true);
    const diag = diagnoseLlmError({
      message: 'OpenAI 兼容接口返回 502 Bad Gateway',
      model: '抗截断-pg-gemini-4-argon',
    });
    expect(diag?.title).toContain('抗截断');
  });

  it('distinguishes 429 shared proxy limit vs daily quota', () => {
    const proxy = diagnoseLlmError({
      message: '429 Too Many Requests: Your prepayment credits are depleted',
    });
    expect(proxy?.title).toContain('共享代理节点');

    const quota = diagnoseLlmError({
      message: '429 Too Many Requests: You exceeded your current quota',
    });
    expect(quota?.tip).toContain('16:00');
  });

  it('offers lower_reasoning action on Budget 0 and 524 timeouts', () => {
    const budget = diagnoseLlmError({
      message: '400 Budget 0 is invalid. This model only works in thinking mode.',
    });
    expect(budget?.action).toBe('lower_reasoning');

    const t524 = diagnoseLlmError({
      message: 'OpenAI 兼容接口返回 524: Cloudflare timeout',
      reasoningEffort: 'high',
    });
    expect(t524?.action).toBe('lower_reasoning');
  });

  it('offers open_connections action on ECONNRESET / DNS errors', () => {
    const net = diagnoseLlmError({ message: 'Read ECONNRESET' });
    expect(net?.action).toBe('open_connections');
    expect(net?.tip).toContain('备用镜像域名');
  });
});
