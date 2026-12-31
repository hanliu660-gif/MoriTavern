// Cross-check the public type surface and every documented usage. No plugin is executed by this test.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const root = new URL('../', import.meta.url);
const sdk = new URL('web/src/extensions/sdk/', root);
const read = url => readFileSync(url, 'utf8');
const parse = url => ts.createSourceFile(fileURLToPath(url), read(url), ts.ScriptTarget.Latest, true);
function methods() {
  const types = parse(new URL('mori.d.ts', sdk));
  const api = types.statements.find(x => ts.isInterfaceDeclaration(x) && x.name.text === 'Mori');
  const result = [];
  for (const space of api.members) {
    for (const member of space.type.members) {
      result.push(space.name.text + '.' + member.name.text);
    }
  }
  return result.sort();
}
function manual() {
  const doc = read(new URL('docs/Mori-Plugin-API-v1.md', root));
  const rows = [...doc.matchAll(/^\| .([a-zA-Z]+\.[a-zA-Z]+). \| ([^|]+) \| ([^|]+) \| .(mori\.[^|]+?). \|$/gm)]
    .map(([, name, cap, note, js]) => ({ name, cap, note, js }));
  const manifest = JSON.parse(doc.match(/```json\n([^`]+)```/)[1]);
  const example = doc.match(/```js\n([^`]+)```/)[1];
  return { rows, manifest, example };
}

test('SDK 和接口手册逐成员对应，每个例子都直接调用声明的成员', () => {
  const { rows } = manual();
  assert.deepEqual(rows.map(x => x.name).sort(), methods());
  for (const { name, js, note } of rows) {
    assert.equal(js.match(/^mori\.([a-zA-Z]+\.[a-zA-Z]+)/)?.[1], name);
    assert.ok(note.includes('→'), name);
  }
});

test('清单示例、完整入口与手册的每项调用都通过严格类型检查', () => {
  const { rows, manifest, example } = manual();
  const source = [
    'import type { PluginManifest } from "./mori";',
    'const demo: PluginManifest = ' + JSON.stringify(manifest) + ';',
    example, ...rows.map(r => r.js + ';'),
    ...rows.filter(r => r.cap !== '无' && !r.cap.includes('按事件')).map((r, i) =>
      'const cap' + i + ': PluginManifest["permissions"][number] = ' + JSON.stringify(r.cap) + ';'),
  ].join('\n');
  const entry = fileURLToPath(new URL('manual-check.ts', sdk));
  const options = { strict: true, noEmit: true, types: [], target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler };
  const host = ts.createCompilerHost(options);
  const reader = host.readFile;
  host.readFile = name => name === entry ? source : reader(name);
  const program = ts.createProgram([entry], options, host);
  const problems = ts.getPreEmitDiagnostics(program);
  assert.equal(problems.length, 0, ts.formatDiagnostics(problems, host));
});
