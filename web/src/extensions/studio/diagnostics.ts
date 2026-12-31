import type { PluginManifest, Capability } from '../contract';
import { EVENT_NAMES } from '../contract';
import type { Mori } from '../sdk/mori';
import { isObject } from './files';

type MethodMap = { [K in keyof Mori]: { [M in keyof Mori[K]]: Capability | null } };
const methods: MethodMap = {
  plugin: { id: null, version: null, hostVersion: null, preview: null, status: null, onStart: null, onStop: null, uninstall: 'ui' },
  ui: { panel: 'ui', dialog: 'ui', button: 'ui', shortcut: 'ui', toast: 'ui' },
  theme: { current: null, apply: 'theme' },
  chat: { current: 'chat.read', messages: 'chat.read', setDraft: 'chat.draft', edit: 'chat.write' },
  character: { current: 'character.read', update: 'character.write' },
  worldbook: { query: 'worldbook.read', update: 'worldbook.write' },
  memory: { query: 'memory.read', update: 'memory.write', add: 'memory.write' },
  variables: { get: 'variables.read', set: 'variables.write', getLocal: 'storage', setLocal: 'storage' },
  model: { generate: 'model' },
  events: { on: null },
  storage: { get: 'storage', set: 'storage', remove: 'storage', keys: 'storage' },
  settings: { get: 'settings', all: 'settings' },
  media: { pick: 'media', asset: null },
  debug: { log: 'debug', warn: 'debug', error: 'debug', elapsed: 'debug' },
};
const fields: Record<string, Record<string, Capability | null>> = methods;
const propertyNames = new Set(['id', 'version', 'hostVersion', 'preview', 'status']);
export interface ScriptIssue { line: number; severity: 'error' | 'warning'; message: string }

function property(expr: Record<string, unknown>): string | null {
  if (!isObject(expr.property)) return null;
  if (expr.computed) return typeof expr.property.value === 'string' ? expr.property.value : null;
  return typeof expr.property.name === 'string' ? expr.property.name : null;
}

function lineOf(node: Record<string, unknown>): number {
  return isObject(node.loc) && isObject(node.loc.start) && typeof node.loc.start.line === 'number'
    ? Math.max(1, node.loc.start.line - 1) : 1;
}

/** 只匹配字面成员调用。别名和复杂表达式不猜测，最终以宿主运行时授权为准。 */
function callIssue(node: Record<string, unknown>, manifest: PluginManifest): string | null {
  const callee = node.callee;
  if (!isObject(callee) || callee.type !== 'MemberExpression') return null;
  const parent = callee.object;
  if (!isObject(parent) || parent.type !== 'MemberExpression' || !isObject(parent.object)
      || parent.object.type !== 'Identifier' || parent.object.name !== 'mori') return null;
  const space = property(parent);
  const method = property(callee);
  if (!space || !method) return null;
  const label = 'mori.' + space + '.' + method;
  if (!Object.hasOwn(fields, space) || !Object.hasOwn(fields[space], method)) return label + ' 不在 v1 接口中。';
  if (space === 'plugin' && propertyNames.has(method)) return label + ' 是只读属性，请去掉调用括号。';
  let needs = fields[space][method];
  const first = Array.isArray(node.arguments) ? node.arguments[0] : null;
  const arg = isObject(first) && typeof first.value === 'string' ? first.value : null;
  if (arg !== null && label === 'mori.events.on') {
    if (!EVENT_NAMES.some(name => name === arg)) return '未知事件 ' + arg + '。';
    if (['message', 'session', 'theme', 'character'].includes(arg)) needs = 'events';
    if (arg === 'modelResult') needs = 'model';
    if (arg === 'mediaResult') needs = 'media';
  }
  if (arg !== null && label === 'mori.media.asset' && !manifest.assets.includes(arg)) {
    return '清单未列出资源 ' + arg + '。';
  }
  return needs && !manifest.permissions.includes(needs) ? label + ' 需要 ' + needs + ' 权限。' : null;
}

export async function inspectScript(source: string, manifest: PluginManifest): Promise<ScriptIssue[]> {
  const { parse } = await import('acorn');
  let tree: unknown;
  try {
    tree = parse('"use strict";\n' + source, {
      ecmaVersion: 'latest', sourceType: 'script', locations: true, allowReturnOutsideFunction: true,
    });
  } catch (e) {
    const line = isObject(e) && isObject(e.loc) && typeof e.loc.line === 'number' ? Math.max(1, e.loc.line - 1) : 1;
    const reason = e instanceof Error ? e.message.replace(/\s*\(\d+:\d+\)$/, '') : '';
    return [{ line, severity: 'error', message: '请检查脚本语法。入口仅支持同步脚本。' + reason }];
  }
  const issues: ScriptIssue[] = [];
  const queue: unknown[] = [tree];
  while (queue.length && issues.length < 50) {
    const node = queue.pop();
    if (Array.isArray(node)) { for (let i = node.length - 1; i >= 0; i--) queue.push(node[i]); continue; }
    if (!isObject(node) || typeof node.type !== 'string') continue;
    const line = lineOf(node);
    if (node.type === 'CallExpression') {
      const message = callIssue(node, manifest);
      if (message) issues.push({ line, severity: 'warning', message });
    }
    if (node.async === true || node.type === 'ImportExpression' || node.type === 'AwaitExpression') {
      issues.push({ line, severity: 'error', message: '入口仅支持同步脚本，不能异步加载或执行。' });
    }
    const children: unknown[] = Object.values(node);
    for (let i = children.length - 1; i >= 0; i--) queue.push(children[i]);
  }
  return issues;
}
