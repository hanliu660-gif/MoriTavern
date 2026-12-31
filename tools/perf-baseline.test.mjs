import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const tool = fileURLToPath(new URL('./perf-baseline.mjs', import.meta.url));
const requests = 8;

// 只测 CLI 的判断和计数。每个用例使用本机随机端口、临时基线和进程内生成的测试值。
async function run(t, opts = {}) {
  const { p95 = 30_000, delay = 0, error, args = [], sessions, baseline, strict = false } = opts;
  const dir = mkdtempSync(join(tmpdir(), 'mori-perf-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'baseline.json');
  if (baseline !== 'missing') {
    const endpoints = { characters_list: { p95 }, chat_history: { p95 } };
    if (baseline === 'partial') delete endpoints.chat_history;
    writeFileSync(file, JSON.stringify({ endpoints }));
  }
  const ephemeral = randomUUID();
  const counters = { total: 0, empty: 0, filled: 0 };
  const server = createServer(async (req, res) => {
    counters.total++;
    function send(result, status = 200) {
      res.writeHead(status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result));
    }
    const url = new URL(req.url, 'http://127.0.0.1');
    if (url.pathname === '/api/bootstrap') return send({ token: ephemeral });
    if (url.pathname === '/api/characters') return send({ characters: [{ id: 'one' }] });
    if (url.pathname === '/api/chat/sessions') {
      if (sessions === 'failed') return send({}, 503);
      const list = [{ id: 'empty', message_count: 0 }, { id: 'filled', message_count: 1 }];
      if (sessions === 'empty') list.pop();
      if (sessions === 'legacy') list.forEach(s => delete s.message_count);
      if (url.searchParams.has('character_id')) list.reverse();
      return send({ sessions: list });
    }
    if (url.pathname !== '/api/chat/history') return send({}, 404);
    if (url.searchParams.get('session_id') === 'empty') {
      counters.empty++;
      return send({ messages: [] });
    }
    const count = ++counters.filled;
    if (delay) await pause(delay);
    if (count > 5 && error === 'all') return send({}, 500);
    // 第 8 次一定落在 5 次预热后的正式采样区间。
    if (count === 8) {
      if (error === 'disconnect') return res.destroy();
      if (error === 'http') return send({}, 503);
      if (error === 'empty') return send({}, 304);
    }
    if (sessions === 'stale') return send({ messages: [] });
    return send({ messages: [{ id: 1, content: 'test' }] });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    server.close();
    server.closeAllConnections?.();
  });
  const base = 'http://127.0.0.1:' + server.address().port;
  const child = spawn(process.execPath, [
    tool, '--base', base, '--baseline', file,
    ...(args.includes('-c') ? [] : ['-c', '1']),
    ...(args.includes('-n') ? [] : ['-n', String(requests)]),
    ...(strict ? ['--strict'] : []), ...args,
  ], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'], timeout: 20_000 });
  let output = '';
  child.stdout.setEncoding('utf8').on('data', part => { output += part; });
  child.stderr.setEncoding('utf8').on('data', part => { output += part; });
  const [code, signal] = await once(child, 'close');
  assert.equal(signal, null);
  assert.equal(output.includes(ephemeral), false);
  const prefix = '[perf] JSON: ';
  const line = output.split(/\r?\n/).find(v => v.startsWith(prefix));
  return { code, counters, report: line ? JSON.parse(line.slice(prefix.length)) : null };
}

for (const [name, opts] of [
  ['历史响应有 HTTP 错误且基线低于 5 毫秒', { p95: 1 }],
  ['基线文件缺失', { baseline: 'missing' }],
  ['基线缺少一个端点', { baseline: 'partial' }],
  ['停用耗时阈值', { args: ['--max-p95-factor', '0'] }],
  ['响应不包含数据', { error: 'empty' }],
  ['连接中断', { error: 'disconnect' }],
  ['所有历史请求失败', { error: 'all' }],
]) {
  test(name + '时仍按失败计数并输出完整报告', async t => {
    const { code, report } = await run(t, { error: 'http', ...opts });
    assert.equal(code, 1);
    assert.ok(report?.failures.length);
    const s = report.endpoints.chat_history;
    assert.equal(s.errors, opts.error === 'all' ? requests : 1);
    assert.equal(s.count + s.errors, requests);
    assert.equal(report.endpoints.characters_list.count, requests);
  });
}

test('优先选择有消息的会话，兼容不带计数的旧列表', async t => {
  for (const sessions of ['counted', 'legacy']) {
    const { code, counters, report } = await run(t, { strict: true, sessions });
    assert.equal(code, 0);
    assert.ok(counters.empty <= 1 && counters.filled >= requests);
    assert.equal(report.endpoints.chat_history.count, requests);
  }
});

test('无历史可采集时普通模式保留已有端点，查询出错时必须失败', async t => {
  const empty = await run(t, { sessions: 'empty' });
  assert.equal(empty.code, 0);
  assert.equal(empty.report.endpoints.chat_history, undefined);
  assert.equal((await run(t, { sessions: 'failed' })).code, 1);
});

test('正式对照要求有效的双端基线、非空历史及有效延迟系数', async t => {
  for (const opts of [
    { sessions: 'empty' }, { sessions: 'stale' }, { baseline: 'missing' },
    { baseline: 'partial' }, { args: ['--max-p95-factor', '0'] },
  ]) {
    assert.equal((await run(t, { strict: true, ...opts })).code, 1);
  }
});

test('普通采集可以不判延迟，开启比较时仍执行原有门槛', async t => {
  const slow = { p95: 5, delay: 16 };
  assert.equal((await run(t, slow)).code, 1);
  assert.equal((await run(t, { ...slow, args: ['--max-p95-factor', '0'] })).code, 0);
  assert.equal((await run(t, { baseline: 'missing' })).code, 0);
});

test('不合法的计数、并发、阈值与未知参数在首个 HTTP 请求之前失败', async t => {
  for (const args of [['-n', '1.5'], ['-c', '0'], ['--max-p95-factor', 'NaN'], ['--strcit']]) {
    const { code, counters } = await run(t, { args });
    assert.equal(code, 1);
    assert.equal(counters.total, 0);
  }
});
