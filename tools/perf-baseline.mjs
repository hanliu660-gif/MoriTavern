#!/usr/bin/env node
/**
 * 森屿性能基线压测脚本。仅使用 Node 18+ 内置接口。
 *
 * 用法:
 *   node tools/perf-baseline.mjs [--base http://127.0.0.1:3001] [-c 20] [-n 100]
 *                                [--max-p95-factor 1.25] [--baseline tools/perf-baseline.json] [--strict]
 *
 * 前提:Kedai 服务已在 --base 地址运行(脚本自动从 /api/bootstrap 取 token)。
 * 输出:各端点 p50 / p95 / 平均延迟与吞吐量,附 JSON 行便于落档对比。
 *
 * 退出码(2026-09-14 性能门禁):
 *   0 = 全部端点达标(或未启用阈值);
 *   1 = 任一端点超出阈值 / errors > 0 / 脚本自身失败。
 * JSON 行**先输出后判退**,失败时仍可落档对比。
 *
 * 阈值语义(与 docs/功能-变更史.md 口径一致):
 *   当前 p95 <= 基线 p95 × factor,且 errors == 0 视为达标。
 *   普通模式下，缺少基线或系数不大于 0 时不比较耗时，无可用历史时只采集角色列表。
 *   --strict 用于正式对照，要求两个端点的基线值、正系数和有消息的会话。
 *   低于原有 5 毫秒地板时只跳过耗时比较。请求失败始终计入失败并令退出码为 1。
 */

function options(args) {
  const values = new Map();
  for (let i = 0; i < args.length; i++) {
    const flag = args[i];
    if (values.has(flag)) throw new Error('参数重复');
    if (flag === '--strict') {
      values.set(flag, true);
      continue;
    }
    if (!['--base', '--baseline', '--max-p95-factor', '-n', '-c'].includes(flag)) {
      throw new Error('不支持此参数');
    }
    const value = args[++i];
    if (!value?.trim() || value.startsWith('--')) throw new Error('缺少参数值');
    values.set(flag, value);
  }
  const strict = values.has('--strict');
  const requests = Number(values.get('-n') ?? 100);
  const concurrency = Number(values.get('-c') ?? 20);
  const factor = Number(values.get('--max-p95-factor') ?? 1.25);
  if (![requests, concurrency].every(n => Number.isSafeInteger(n) && n > 0)) {
    throw new Error('请求次数和并发数必须是正整数');
  }
  if (!Number.isFinite(factor) || (strict && factor <= 0)) throw new Error('延迟系数无效');
  const base = new URL(values.get('--base') ?? 'http://127.0.0.1:3001');
  if (!['http:', 'https:'].includes(base.protocol) || base.username || base.password || base.search || base.hash) {
    throw new Error('请提供不含账号、参数和片段的 HTTP 服务地址');
  }
  return { base: base.href.replace(/\/$/, ''), concurrency, requests, factor, strict,
    baseline: values.get('--baseline') ?? 'tools/perf-baseline.json' };
}

let args;
try {
  args = options(process.argv.slice(2));
} catch {
  console.error('[perf] 参数无效，请检查服务地址、基线文件、正整数采样数及延迟系数。');
  process.exit(1);
}
const { base: BASE, concurrency: CONCURRENCY, requests: REQUESTS, strict: STRICT,
  factor: MAX_P95_FACTOR, baseline: BASELINE_PATH } = args;
const ABSOLUTE_FLOOR_MS = 5;

function request(path, token) {
  return fetch(`${BASE}${path}`, {
    headers: token ? authHeaders(token) : {},
    redirect: 'error',
    signal: AbortSignal.timeout(30_000),
  });
}

async function getToken() {
  const res = await request('/api/bootstrap');
  if (!res.ok) throw new Error(`bootstrap 失败: HTTP ${res.status}`);
  const data = await res.json();
  if (!data.token) throw new Error('bootstrap 响应缺少 token 字段');
  return data.token;
}

function authHeaders(token) {
  return { Authorization: `Bearer ${token}` };
}

/** 读完响应体计入耗时。每次连接中断也占一个样本，不能让其它并发请求丢失。 */
async function sample(path, token) {
  const started = performance.now();
  try {
    const res = await request(path, token);
    const bytes = await res.arrayBuffer();
    return { ms: performance.now() - started, ok: res.status === 200 && bytes.byteLength > 0 };
  } catch {
    return { ok: false };
  }
}

async function hammer(path, token) {
  const latencies = [];
  let next = 0;
  const started = performance.now();
  async function worker() {
    while (true) {
      const i = next++;
      if (i >= REQUESTS) return;
      latencies.push(await sample(path, token));
    }
  }
  await Promise.all(Array.from({ length: Math.min(CONCURRENCY, REQUESTS) }, worker));
  const wallMs = performance.now() - started;
  return { latencies, wallMs };
}

function stats(samples) {
  const ok = samples.filter((s) => s.ok);
  const arr = ok.map((s) => s.ms).sort((a, b) => a - b);
  if (arr.length === 0) return { count: 0, errors: samples.length, p50: null, p95: null, avg: null };
  const pick = (q) => arr[Math.min(arr.length - 1, Math.floor(arr.length * q))];
  const avg = arr.reduce((a, b) => a + b, 0) / arr.length;
  return {
    count: arr.length,
    errors: samples.length - ok.length,
    p50: +pick(0.5).toFixed(1),
    p95: +pick(0.95).toFixed(1),
    avg: +avg.toFixed(1),
  };
}

/** 无角色过滤的会话接口会返回 message_count。旧服务未提供计数时先读取实际历史。 */
async function rows(path, token, key) {
  const res = await request(path, token);
  if (res.status !== 200) throw new Error('读取样本失败');
  const result = await res.json();
  const list = Array.isArray(result) ? result : result?.[key];
  if (!Array.isArray(list)) throw new Error('样本格式不正确');
  return list;
}

async function historyPath(token) {
  const sessions = await rows('/api/chat/sessions', token, 'sessions');
  for (const session of sessions) {
    if (session.message_count === 0) continue;
    if (typeof session.id !== 'string' || !session.id) throw new Error('无法确定会话');
    const path = '/api/chat/history?session_id=' + encodeURIComponent(session.id);
    if (!STRICT && Number.isSafeInteger(session.message_count) && session.message_count > 0) return path;
    if ((await rows(path, token, 'messages')).length > 0) return path;
  }
  return null;
}

async function loadBaseline() {
  try {
    const fs = await import('node:fs/promises');
    const data = JSON.parse(await fs.readFile(BASELINE_PATH, 'utf8'));
    return data.endpoints || data;
  } catch {
    return null;
  }
}

function checkLatency(name, result, baseline, failures) {
  const baseP95 = baseline?.[name]?.p95;
  if (MAX_P95_FACTOR <= 0 || !Number.isFinite(baseP95) || baseP95 < 0) {
    if (STRICT) failures.push(name + ' 缺少有效基线');
    console.log('[perf] ' + name + ' 本轮不比较耗时');
    return;
  }
  if (result.p95 === null) return;
  if (result.p95 < ABSOLUTE_FLOOR_MS || baseP95 < ABSOLUTE_FLOOR_MS) {
    console.log(`[perf] ${name} p95 低于 ${ABSOLUTE_FLOOR_MS} 毫秒，跳过耗时比较`);
    return;
  }
  const limit = +(baseP95 * MAX_P95_FACTOR).toFixed(1);
  if (result.p95 > limit) {
    failures.push(`${name} p95=${result.p95}ms > ${limit}ms (基线 ${baseP95}ms × ${MAX_P95_FACTOR})`);
  }
}

async function main() {
  const baseline = await loadBaseline();
  const failures = [];
  const report = {
    base: BASE, concurrency: CONCURRENCY, requestsPerEndpoint: REQUESTS,
    at: new Date().toISOString(), endpoints: {},
    thresholds: { maxP95Factor: MAX_P95_FACTOR, absoluteFloorMs: ABSOLUTE_FLOOR_MS, baselineLoaded: !!baseline },
    failures,
  };
  console.log(`[perf] base=${BASE} 并发=${CONCURRENCY} 每端点请求数=${REQUESTS}`);
  const targets = [{ name: 'characters_list', path: '/api/characters' }];
  let token;
  try {
    token = await getToken();
    const path = await historyPath(token);
    if (path) targets.push({ name: 'chat_history', path });
    else if (STRICT) failures.push('chat_history 无非空会话');
    else console.warn('[perf] 没有非空会话，仅采集角色列表');
  } catch {
    failures.push(token ? 'chat_history 无法读取样本' : '本地服务初始化失败');
  }

  if (token) for (const { name, path } of targets) {
    let warmupErrors = 0;
    for (let i = 0; i < 5; i++) {
      if (!(await sample(path, token)).ok) warmupErrors++;
    }
    const { latencies, wallMs } = await hammer(path, token);
    const result = stats(latencies);
    const rps = +(latencies.length / (wallMs / 1000)).toFixed(1);
    report.endpoints[name] = { ...result, rps, warmupErrors };
    console.log(`[perf] ${name} p50=${result.p50 ?? '-'}ms p95=${result.p95 ?? '-'}ms avg=${result.avg ?? '-'}ms rps=${rps} errors=${result.errors}`);
    // 基线缺失、停用延迟比较、低于地板都不能掩盖错误请求。
    if (warmupErrors > 0) failures.push(`${name} 预热失败 ${warmupErrors} 次`);
    if (result.errors > 0) failures.push(`${name} errors=${result.errors} > 0`);
    checkLatency(name, result, baseline, failures);
  }
  console.log('[perf] JSON: ' + JSON.stringify(report));
  if (failures.length > 0) {
    for (const failure of failures) console.error('[perf] ' + failure);
    process.exitCode = 1;
  } else {
    console.log('[perf] 已完成所选端点的采集和检查');
  }
}

main().catch(() => {
  console.error('[perf] 无法完成本次性能检查');
  process.exitCode = 1;
});
