#!/usr/bin/env node
/**
 * 用法为 node tools/select-android-apk.mjs src-tauri/gen/android/app/build/outputs/apk
 * 只读核对本项目正式 APK。标准输出专供打包脚本读取，不回显 Android 工具的输出。
 */
import { spawnSync } from 'node:child_process';
import { lstatSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const expected = 'src-tauri/gen/android/app/build/outputs/apk';
const exe = process.platform === 'win32' ? '.exe' : '';
class SelectionError extends Error {}
function requireOk(ok, message) {
  if (!ok) throw new SelectionError(message);
}

function sdkCommands(env) {
  const sdk = env.ANDROID_HOME || env.ANDROID_SDK_ROOT ||
    (process.platform === 'win32' && env.LOCALAPPDATA ? join(env.LOCALAPPDATA, 'Android', 'Sdk') :
      (env.HOME && join(env.HOME, process.platform === 'darwin' ? 'Library/Android/sdk' : 'Android/Sdk')));
  requireOk(sdk && isAbsolute(sdk), '请设置 Android SDK 的绝对路径。');
  const tools = join(sdk, 'build-tools');
  const versions = readdirSync(tools).filter(name => /^\d+\.\d+\.\d+$/.test(name))
    .sort((a, b) => b.localeCompare(a, 'en', { numeric: true }));
  const java = env.JAVA_HOME ? join(env.JAVA_HOME, 'bin', 'java' + exe) : 'java' + exe;
  for (const version of versions) {
    const aapt = join(tools, version, 'aapt' + exe);
    const signer = join(tools, version, 'lib', 'apksigner.jar');
    // 直接调用 SDK 自带的 JAR，避免在 Windows 上经 cmd 拼接文件名。
    if (statSync(aapt, { throwIfNoEntry: false })?.isFile() && statSync(signer, { throwIfNoEntry: false })?.isFile()) {
      return { aapt, java, signer };
    }
  }
  throw new SelectionError('未找到完整的 Android SDK Build Tools，无法核对 APK。');
}

function plainDir(dir) {
  const info = lstatSync(dir, { throwIfNoEntry: false });
  if (!info) return false;
  requireOk(info.isDirectory() && !info.isSymbolicLink(), 'APK 输出目录含链接或无效路径，请检查构建目录。');
  return true;
}

function* candidates(root, directory) {
  const output = join(root, expected);
  requireOk(typeof directory === 'string' && !/[\r\n]/.test(output) &&
    (directory === expected || directory === join(expected) || directory === output),
  '请仅指定项目的 src-tauri/gen/android/app/build/outputs/apk 目录。');
  // app/build 允许指向既有外置编译目录。此后的 outputs、apk 和各变体必须是实际目录。
  requireOk(plainDir(join(output, '..')) && plainDir(output), '未找到 Android APK 输出目录。');
  for (const flavor of ['', 'universal', 'arm64']) {
    const base = join(output, flavor);
    if (flavor && !plainDir(base)) continue;
    const release = join(base, 'release');
    if (!plainDir(release)) continue;
    for (const name of readdirSync(release)) {
      if (!/^[\w.-]+\.apk$/i.test(name) ||
          /(?:^|[._-])(?:debug|unsigned|androidtest|test|unaligned)(?:[._-]|$)/i.test(name)) continue;
      const path = join(release, name);
      const info = lstatSync(path);
      requireOk(info.isFile() && !info.isSymbolicLink(), 'APK 产物不是普通文件。');
      if (info.size > 0) yield { path, info };
    }
  }
}

function compatible(text, version, code) {
  const lines = text.split(/\r?\n/).map(s => s.trim());
  const pkg = lines.filter(s => s.startsWith('package:'));
  const native = lines.filter(s => s.startsWith('native-code:'));
  if (pkg.length !== 1 || native.length !== 1 || !/^native-code:\s*'arm64-v8a'$/.test(native[0])) return false;
  if (lines.some(s => /^application-(?:debuggable|testOnly)\b/i.test(s))) return false;
  const fields = [...pkg[0].matchAll(/\s(name|versionCode|versionName)='([^']*)'/g)].map(m => [m[1], m[2]]);
  const meta = Object.fromEntries(fields);
  return fields.length === 3 && meta.name === 'io.moritavern.client' &&
    meta.versionName === version && meta.versionCode === String(code);
}

export function selectAndroidApk({ root, directory, env = process.env, run = spawnSync }) {
  const read = name => JSON.parse(readFileSync(join(root, name), 'utf8').replace(/^\uFEFF/, ''));
  const { version } = read('package.json');
  const native = read('src-tauri/tauri.conf.json');
  const code = native.bundle?.android?.versionCode;
  requireOk(typeof version === 'string' && version.length > 0 && version === native.version &&
    Number.isSafeInteger(code) && code > 0 && code <= 2100000000, '项目或 Android 版本声明不一致。');
  const files = [...candidates(root, directory)];
  const none = '未找到与本版一致、签名有效的 ARM64 正式 APK，请检查构建结果。';
  requireOk(files.length, none);
  const { aapt, java, signer } = sdkCommands(env);
  const execute = (tool, args) => {
    const result = run(tool, args, {
      shell: false, encoding: 'utf8', windowsHide: true, timeout: 90000,
      maxBuffer: 4 * 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'],
    });
    requireOk(!result.error && result.status !== null, '无法执行 Android 校验工具，请检查 SDK 和 Java。');
    return result;
  };
  let found;
  for (const { path, info } of files) {
    const result = execute(aapt, ['dump', 'badging', path]);
    if (result.status !== 0 || !compatible(result.stdout, version, code)) continue;
    if (execute(java, ['-jar', signer, 'verify', '--verbose', path]).status !== 0) continue;
    const current = lstatSync(path);
    requireOk(current.isFile() && info.size === current.size && info.mtimeMs === current.mtimeMs &&
      info.dev === current.dev && info.ino === current.ino, '校验期间 APK 发生变化，请重新构建。');
    requireOk(!found, '存在多个符合本版的正式 APK，请清理旧构建产物后重试。');
    found = path;
  }
  requireOk(found, none);
  return found;
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try {
    requireOk(process.argv.length === 3, '请传入唯一的 Android APK 输出目录。');
    const root = fileURLToPath(new URL('../', import.meta.url));
    const apk = selectAndroidApk({ root, directory: process.argv[2] });
    process.stdout.write(apk + '\n');
  } catch (error) {
    console.error(error instanceof SelectionError ? error.message : '无法读取版本、SDK 或 Android 产物，请检查路径。');
    process.exitCode = 1;
  }
}
