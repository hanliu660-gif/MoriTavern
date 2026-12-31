import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const files = [
  'package.json', 'web/package.json', 'package-lock.json', 'MAINTENANCE.md',
  'server-rs/Cargo.toml', 'src-tauri/Cargo.toml', 'launcher/Cargo.toml',
  'crates/mori-vocab/Cargo.toml', 'crates/mori-embed/Cargo.toml',
  'src-tauri/tauri.conf.json', 'src-tauri/gen/android/app/build.gradle.kts',
  'web/src/components/settings/UpdatesSection.vue',
  'Cargo.lock', 'launcher/Cargo.lock', 'harmony/rust-bridge/Cargo.lock',
];
const script = 'tools/mori-version.mjs';
function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), '森屿 版本 '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const read = path => readFileSync(join(dir, path), 'utf8');
  const write = (path, content) => writeFileSync(join(dir, path), content);
  const run = (...args) => spawnSync(process.execPath, [join(dir, script), ...args], { cwd: tmpdir(), encoding: 'utf8' });
  for (const path of files.concat(script)) cpSync(join(root, path), join(dir, path));
  const current = JSON.parse(read('package.json')).version;
  const code = () => JSON.parse(read('src-tauri/tauri.conf.json')).bundle.android.versionCode;
  return { read, write, run, code, current, snapshot: () => files.map(read) };
}
test('完整检查脚本的所有 Node 自测文件必须存在，并包含插件协议和运行边界', () => {
  const ps = readFileSync(join(root, 'tools/check-all.ps1'), 'utf8');
  const suite = ps.match(/tools\/[\w./-]+\.test\.mjs/g);
  assert.ok(suite?.length);
  for (const path of suite) assert.ok(existsSync(join(root, path)), path);
  for (const name of ['mori-bridge', 'mori-sdk', 'mori-version']) {
    assert.ok(suite.includes('tools/' + name + '.test.mjs'));
  }
});
test('当前版本一致，检查和预览均不写入，重复执行同一版本不占用版本码', t => {
  const { run, snapshot, current } = fixture(t);
  const before = snapshot();
  assert.equal(run('--check').status, 0);
  assert.equal(run('8.2.1', '-DryRun').status, 0);
  assert.equal(run(current).status, 0);
  assert.deepEqual(snapshot(), before);
});
test('更新五个产品包和三份 Rust 锁，保留同版本号的第三方依赖', t => {
  const { read, write, run, current, code } = fixture(t);
  const initialCode = code();
  const cargo = '\n[[package]]\nname = "unrelated"\nversion = "' + current + '"\n';
  write('Cargo.lock', read('Cargo.lock') + cargo);
  const lock = JSON.parse(read('package-lock.json'));
  lock.packages['node_modules/unrelated'] = { name: 'unrelated', version: current };
  write('package-lock.json', JSON.stringify(lock, null, 2) + '\n');
  const result = run('8.2.1.7');
  assert.equal(result.status, 0, result.stderr);
  for (const path of files.filter(x => x.endsWith('Cargo.toml'))) {
    assert.ok(read(path).includes('version = "8.2.1+7"'), path);
  }
  for (const path of files.filter(x => x.endsWith('Cargo.lock'))) {
    assert.match(read(path), /name = "mori-\w+"\r?\nversion = "8\.2\.1\+7"/);
  }
  assert.equal(code(), initialCode + 1);
  assert.ok(read('Cargo.lock').endsWith(cargo));
  const updated = JSON.parse(read('package-lock.json'));
  assert.equal(updated.packages['node_modules/unrelated'].version, current);
  assert.equal(updated.packages.web.version, '8.2.1+7');
  assert.equal(updated.packages[''].version, '8.2.1+7');
  assert.equal(run('--check').status, 0);
});
test('旧版本码、未知参数、超限、缺失的声明和异常身份在写入前拒绝', t => {
  const { run, code, read, write, snapshot } = fixture(t);
  const original = snapshot();
  for (const args of [
    ['8.2.1', '--android-code', String(code() - 1)],
    ['8.2.1', '--android-code', String(code())],
    ['8.2.1', '--android-code', '2100000001'], ['8.2.1', '--dryrunz'], ['8.2.1-01'], ['8.2.1+'],
  ]) {
    assert.notEqual(run(...args).status, 0);
    assert.deepEqual(snapshot(), original);
  }
  const gradle = 'src-tauri/gen/android/app/build.gradle.kts';
  const manifest = read(gradle);
  write(gradle, manifest.replace('io.moritavern.client', 'example.other.app'));
  assert.notEqual(run('--check').status, 0);
  write(gradle, manifest);
  write('launcher/Cargo.lock', '');
  const bad = snapshot();
  assert.notEqual(run('8.2.1').status, 0);
  assert.deepEqual(snapshot(), bad);
});
test('核对模式拦截独立 crate 版本漂移，允许显式指定更高的安卓编号', t => {
  const { run, code, read, write } = fixture(t);
  const path = 'crates/mori-vocab/Cargo.toml';
  write(path, read(path).replace(/^version = .+$/m, 'version = "0.0.1"'));
  assert.notEqual(run('--check').status, 0);
  const expected = code() + 12;
  assert.equal(run('8.2.1', '--android-code', String(expected)).status, 0);
  assert.equal(code(), expected);
  assert.equal(run('--check').status, 0);
});


test('直接打包与三个交付平台都先核对版本，正式 APK 交给同一选择器', () => {
  const read = path => readFileSync(join(root, path), 'utf8');
  for (const path of ['build.ps1', 'tools/build-portable.ps1']) {
    const ps = read(path);
    assert.ok(/mori-version\.mjs["']?\)? --check/.test(ps), path);
  }
  const release = read('.github/workflows/release-dual.yml');
  for (const name of ['Windows x64 Portable', 'Android ARM64 APK', 'Linux x64']) {
    const start = release.indexOf('name: Build ' + name);
    assert.ok(start > 0, name);
    const job = release.slice(start, release.indexOf('npm ci', start));
    assert.ok(job.includes('node tools/mori-version.mjs --check'), name);
  }
  assert.ok(release.includes('node tools/select-android-apk.mjs'));
  assert.ok(!release.includes('find src-tauri/gen/android/app/build/outputs/apk'));
  const build = read('build.ps1');
  assert.ok(build.includes('select-android-apk.mjs'));
  assert.ok(!build.includes('-Recurse -Filter "*.apk"'));
});
