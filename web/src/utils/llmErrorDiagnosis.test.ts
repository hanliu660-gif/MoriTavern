import { describe, expect, it } from 'vitest';
import { diagnoseLlmError, hasAntiTruncPrefix } from './llmErrorDiagnosis';

describe('llmErrorDiagnosis', () => {
  it('keeps the gateway diagnosis for a model with an anti-truncation prefix', () => {
    expect(hasAntiTruncPrefix('抗截断-pg-gemini-4-argon')).toBe(true);
    const diag = diagnoseLlmError({
      message: 'OpenAI 兼容接口返回 502 Bad Gateway',
      model: '抗截断-pg-gemini-4-argon',
    });
    expect(diag?.title).toContain('502');
    expect(diag?.tip).toContain('抗截断');
  });

  it('distinguishes explicit credit exhaustion from generic rate limits', () => {
    const proxy = diagnoseLlmError({
      message: '429 Too Many Requests: Your prepayment credits are depleted',
    });
    expect(proxy?.title).toContain('额度不足');

    const quota = diagnoseLlmError({
      message: '429 Too Many Requests: You exceeded your current quota',
    });
    expect(quota?.tip).toContain('剩余额度');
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
    expect(net?.tip).toContain('网络');
  });
});

describe('通用错误不推断渠道', () => {
  it.each([401, 403, 404, 429, 499, 502, 503, 504, 524])('HTTP %i 只给出通用诊断', (status) => {
    const diag = diagnoseLlmError({ message: '上游请求失败', code: 'http_' + status, model: 'local' });
    expect(diag).not.toBeNull();
    expect(diag?.title).toContain(String(status));
    expect(JSON.stringify(diag)).not.toMatch(/PG|公益站|AdGuard|AI Studio|假流式|124s|16:00|共享梯子/);
  });

  it('常见接口错误不猜测 PG、Google 账号或节点原因', () => {
    for (const message of [
      '401 Unauthorized', 'caller does not have permission', '404 Not Found', 'HTTP 499',
      '上游返回 502 Bad Gateway', '503 Service Unavailable', 'bootstrap_timeout', 'resign_no_page_send',
      '429 Too Many Requests', 'account must be verified', 'tokens allowed 131072', 'ECONNRESET',
    ]) {
      const diag = diagnoseLlmError({ message });
      expect(diag).not.toBeNull();
      expect(JSON.stringify(diag)).not.toMatch(/PG|公益站|AdGuard|AI Studio|Google|共享梯子|16:00|假流式|命中风控/);
    }
  });

  it('忽略更长数字、请求标识和 token 数，优先使用结构化状态码', () => {
    for (const message of ['15024 tokens', 'request_id=abc401def', 'id=502', '429 tokens remaining']) {
      expect(diagnoseLlmError({ message })).toBeNull();
    }
    expect(diagnoseLlmError({ code: 'http_503', message: '上游返回 502' })?.title).toContain('503');
    expect(diagnoseLlmError({ message: 'HTTP 502: upstream connection timed out' })?.title).toContain('502');
  });
});
