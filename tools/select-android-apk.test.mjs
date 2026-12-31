import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { selectAndroidApk } from './select-android-apk.mjs';

const output = 'src-tauri/gen/android/app/build/outputs/apk';
const metadata = [
  "package: name='io.moritavern.client' versionCode='5005' versionName='0.5.5' platformBuildVersionCode='36'",
  "application-label:'森屿'",
  "native-code: 'arm64-v8a'",
].join('\r\n');
const extension = process.platform === 'win32' ? '.exe' : '';

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), '森屿 APK '));
  t.after(() => rmSync(root, { force: true, recursive: true }));
  const target = join(root, output);
  const sdk = join(root, 'Android SDK');
  const buildTools = join(sdk, 'build-tools', '35.0.0');
  const java = join(root, 'JDK');
  const reports = new Map();
  const calls = [];
  const write = (file, contents) => {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
  };
  const config = (name = '0.5.5', code = 5005) => write(join(root, 'src-tauri/tauri.conf.json'),
    JSON.stringify({ version: name, identifier: 'com.kedai.app', bundle: { android: { versionCode: code } } }));
  config();
  write(join(root, 'package.json'), JSON.stringify({ version: '0.5.5' }));
  write(join(buildTools, 'aapt' + extension), 'fixture');
  write(join(buildTools, 'lib/apksigner.jar'), 'fixture');
  write(join(java, 'bin/java' + extension), 'fixture');
  mkdirSync(target, { recursive: true });
  const apk = (file, info = metadata, signed = true) => {
    const path = join(target, file);
    write(path, 'fixture');
    reports.set(path, { info, signed });
    return path;
  };
  const fakeRun = (tool, args, options) => {
    assert.equal(options.shell, false);
    const file = args.at(-1);
    assert.ok(reports.has(file));
    calls.push([tool, file]);
    if (tool === join(buildTools, 'aapt' + extension)) {
      assert.deepEqual(args.slice(0, -1), ['dump', 'badging']);
      return { status: 0, stdout: reports.get(file).info };
    }
    assert.equal(tool, join(java, 'bin/java' + extension));
    assert.deepEqual(args.slice(0, -1), ['-jar', join(buildTools, 'lib/apksigner.jar'), 'verify', '--verbose']);
    return { status: reports.get(file).signed ? 0 : 1, stdout: '' };
  };
  const run = (arg = output, probe = fakeRun) => selectAndroidApk({
    root, directory: arg, env: { ANDROID_HOME: sdk, JAVA_HOME: java }, run: probe,
  });
  return { root, target, apk, config, calls, run, fakeRun, buildTools };
}

test('只选本次正式版，跳过遗留调试、测试、未签名及旧版产物', t => {
  const f = fixture(t);
  f.apk('universal/debug/old-debug.apk');
  f.apk('universal/release/app-debug.apk');
  f.apk('universal/release/app-release-unsigned.apk');
  f.apk('universal/release/app-release-androidTest.apk');
  f.apk('universal/release/app-old-release.apk', metadata.replace('5005', '5004'));
  f.apk('arm64/release/app-other-release.apk', metadata, false);
  const accepted = f.apk('universal/release/app-universal-release.apk');
  assert.equal(f.run(), accepted);
  assert.ok(f.calls.every(([, path]) => !/debug|unsigned|androidTest/.test(basename(path))));
  assert.equal(f.run(f.target), accepted);
});

test('缺失、空目录和多个有效产物都停止打包', t => {
  const f = fixture(t);
  assert.throws(() => f.run(), /没有|未找到/);
  f.apk('release/app-release.apk');
  f.apk('arm64/release/app-arm64-release.apk');
  assert.throws(() => f.run(), /多个|唯一/);
  rmSync(f.target, { recursive: true });
  assert.throws(() => f.run());
});

test('错误应用、旧版、错架构、混合架构、可调试和不可验签的包不能单独通过', t => {
  const f = fixture(t);
  const name = 'universal/release/app-universal-release.apk';
  for (const invalid of [
    metadata.replace('io.moritavern.client', 'com.kedai.app'),
    metadata.replace('5005', '5004'), metadata.replace('0.5.5', '0.5.4'),
    metadata.replace('arm64-v8a', 'armeabi-v7a'), metadata + " 'x86_64'",
    metadata + '\napplication-debuggable', metadata.split('native-code')[0],
    metadata + '\nnative-code: \'x86_64\'', metadata + '\n' + metadata, '',
  ]) {
    f.apk(name, invalid);
    assert.throws(() => f.run());
  }
  f.apk(name, metadata, false);
  assert.throws(() => f.run());
  f.apk(name);
  assert.throws(() => f.run(output, () => ({ status: 1, stdout: metadata })));
  assert.throws(() => f.run(output, () => ({ status: null, stdout: metadata })));
  rmSync(join(f.buildTools, 'lib/apksigner.jar'));
  assert.throws(() => f.run());
});

test('拒绝外部路径、上跳路径及软链接目录', t => {
  const f = fixture(t);
  const elsewhere = join(f.root, 'foreign');
  mkdirSync(elsewhere);
  f.apk('release/app-release.apk');
  for (const invalid of [elsewhere, output + '/../apk', join(f.target, 'release'), '', 'dist/android']) {
    assert.throws(() => f.run(invalid));
  }
  symlinkSync(elsewhere, join(f.target, 'universal'), process.platform === 'win32' ? 'junction' : 'dir');
  assert.throws(() => f.run());
});

test('程序版本或编号无效时不调用 Android 工具', t => {
  const f = fixture(t);
  f.apk('universal/release/app-universal-release.apk');
  for (const [name, code] of [['0.5.4', 5005], ['0.5.5', 0], ['0.5.5', '5005']]) {
    f.config(name, code);
    assert.throws(() => f.run());
    assert.equal(f.calls.length, 0);
  }
});

test('命令行拒绝未知参数且不向标准输出写入错误文本', () => {
  const script = fileURLToPath(new URL('./select-android-apk.mjs', import.meta.url));
  for (const args of [[], [resolve('not-apk')], [output, '--unknown']]) {
    const out = spawnSync(process.execPath, [script, ...args], { encoding: 'utf8' });
    assert.notEqual(out.status, 0);
    assert.equal(out.stdout, '');
    assert.ok(out.stderr.length);
  }
});

test('允许既有 app/build 编译目录联接，不允许 APK 检查期间被替换', t => {
  const f = fixture(t);
  const redirected = join(f.root, '外置编译目录');
  const build = dirname(dirname(f.target));
  rmSync(build, { recursive: true });
  mkdirSync(redirected);
  symlinkSync(redirected, build, process.platform === 'win32' ? 'junction' : 'dir');
  const valid = f.apk('arm64/release/app-arm64-release.apk');
  assert.equal(f.run(), valid);
  assert.throws(() => f.run(output, (command, args, options) => {
    const result = f.fakeRun(command, args, options);
    if (args.includes('verify')) writeFileSync(valid, 'replaced while verifying');
    return result;
  }), /变化/);
});

test('较新 SDK 目录缺少验签工具时回退到完整的 Build Tools', t => {
  const f = fixture(t);
  mkdirSync(join(dirname(f.buildTools), '36.0.0'));
  const valid = f.apk('release/app-release.apk');
  assert.equal(f.run(), valid);
});
