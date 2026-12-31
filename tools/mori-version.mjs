#!/usr/bin/env node
// Keep the user-facing product, packaged resources, and frozen Rust/npm dependency graphs in sync.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const read = file => readFileSync(join(root, file), 'utf8');
const json = text => JSON.parse(text.replace(/^\uFEFF/, ''));
const packages = {
  'server-rs': 'mori-server',
  'src-tauri': 'mori-desktop',
  'crates/mori-embed': 'mori-embed',
  'crates/mori-vocab': 'mori-vocab',
  launcher: 'mori-launcher',
};
const native = 'src-tauri/tauri.conf.json';
const gradle = 'src-tauri/gen/android/app/build.gradle.kts';
const about = 'web/src/components/settings/UpdatesSection.vue';
const locks = {
  'Cargo.lock': ['mori-server', 'mori-desktop', 'mori-embed', 'mori-vocab'],
  'launcher/Cargo.lock': ['mori-launcher'],
  'harmony/rust-bridge/Cargo.lock': ['mori-server', 'mori-embed', 'mori-vocab'],
};

function requireValid(ok, message) {
  if (!ok) throw new Error(message);
}
function normalize(input) {
  const version = input.replace(/^(\d+\.\d+\.\d+)\.(\d+)$/, '$1+$2');
  const match = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([\w.-]+))?(?:\+([\w.-]+))?$/.exec(version);
  requireValid(match && !version.includes('_') && !version.includes('..'), '版本格式应为 x.y.z，可带预发布或构建标识。');
  requireValid(![match[4], match[5]].some(id => id && (id.startsWith('.') || id.endsWith('.'))), '版本标识不能含空段。');
  requireValid(!match[4]?.split('.').some(id => /^0\d+$/.test(id)), '预发布编号不能有前导零。');
  return version;
}
function plan(args) {
  const checking = args.length === 1 && args[0] === '--check';
  const current = json(read('package.json')).version;
  const version = normalize(checking ? current : (args[0] || ''));
  let dry = checking;
  let requested;
  for (let i = 1; i < args.length; i++) {
    if (['--dry-run', '-DryRun'].includes(args[i])) dry = true;
    else if (['--android-code', '-AndroidVersionCode'].includes(args[i])) {
      requireValid(requested === undefined && /^[1-9]\d*$/.test(args[i+1]), '请指定一个有效的 Android 版本码。');
      requested = Number(args[++i]);
    } else throw new Error('无法识别的版本参数。');
  }
  const previous = json(read(native)).bundle.android.versionCode;
  const code = requested ?? (previous + Number(version !== current));
  requireValid(Number.isSafeInteger(previous) && Number.isSafeInteger(code) && code > 5004 && code <= 2100000000 &&
    (code > previous || (version === current && code === previous)), 'Android 版本码必须有效，新版须高于已使用的编号。');
  requireValid(/^\s*applicationId\s*=\s*"io\.moritavern\.client"\s*$/m.test(read(gradle)), 'Android 应用标识与升级目标不符。');

  const pending = new Map();
  function change(file, expression, value = version, expected = 1) {
    const original = pending.get(file)?.original ?? read(file);
    const before = pending.get(file)?.after ?? original;
    const hits = before.match(expression)?.length ?? 0;
    requireValid(hits === expected, file + ' 的版本声明不完整或有重复。');
    const after = before.replace(expression, (_, left, right) => left + value + right);
    if (after !== original) pending.set(file, { original, after });
  }
  for (const file of ['package.json', 'web/package.json', native]) {
    change(file, /^([ \t]*"version"\s*:\s*")[^"]+(")/gm);
  }
  change(native, /("versionCode"\s*:\s*)\d+(\s*[,}])/g, code);
  change('package-lock.json', /("name"\s*:\s*"moritavern(?:-web)?"\s*,\s*"version"\s*:\s*")[^"]+(")/g, version, 3);
  const lock = json(pending.get('package-lock.json')?.after ?? read('package-lock.json'));
  requireValid([lock, lock.packages[''], lock.packages.web].every(pkg => pkg.version === version), 'npm 工作区版本未对齐。');
  for (const [dir, name] of Object.entries(packages)) {
    const file = dir + '/Cargo.toml';
    requireValid(read(file).includes('name = "' + name + '"'), file + ' 的包名不符。');
    change(file, /^(version[ \t]*=[ \t]*")[^"]+(")/gm);
  }
  for (const [file, names] of Object.entries(locks)) {
    for (const name of names) {
      change(file, new RegExp('^(name = "' + name + '"\\r?\\nversion = ")[^"]+(")', 'gm'));
    }
  }
  change(about, /(const FALLBACK_VERSION = ')[^']+(')/g);
  change('MAINTENANCE.md', /^(本文面向 )[^ ]+( 源码)/gm);
  for (const [file, { after }] of pending) {
    if (file.endsWith('.json')) json(after);
  }
  if (checking && pending.size) throw new Error('版本不一致，请检查 ' + [...pending.keys()].join('、'));
  return { pending, version, code, dry };
}

try {
  const { pending, version, code, dry } = plan(process.argv.slice(2));
  const written = [];
  if (!dry) {
    try {
      for (const [file, { original, after }] of pending) {
        requireValid(read(file) === original, file + ' 在核对期间发生了变化。');
        written.push(file);
        writeFileSync(join(root, file), after);
      }
    } catch (error) {
      for (const file of written.reverse()) writeFileSync(join(root, file), pending.get(file).original);
      throw error;
    }
  }
  console.log('森屿 ' + version + '，Android ' + code + '。' + (dry ? '预览改动 ' : '已更新 ') + pending.size + ' 个文件。');
  for (const file of pending.keys()) console.log('  ' + file);
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}

