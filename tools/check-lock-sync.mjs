#!/usr/bin/env node
// Cargo.lock 统一校验(2026-12-04 Wave 2A 升级):
// 仓库已合并为统一根 Cargo Workspace(单一根 Cargo.lock,单一 target/),
// 彻底消除 server-rs/Cargo.lock 与 src-tauri/Cargo.lock 双锁漂移的根因。
// 本门禁确认根 Cargo.lock 存在且不残留历史分叉的 server-rs/Cargo.lock 或 src-tauri/Cargo.lock。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ROOT_LOCK = path.join(ROOT, 'Cargo.lock');
const LEGACY_LOCKS = [
  ['server-rs/Cargo.lock', path.join(ROOT, 'server-rs', 'Cargo.lock')],
  ['src-tauri/Cargo.lock', path.join(ROOT, 'src-tauri', 'Cargo.lock')],
];

console.log('========== Cargo.lock 统一性检查 ==========');

if (!fs.existsSync(ROOT_LOCK)) {
  console.error('[FAIL] 缺少根 Cargo.lock');
  process.exit(1);
}

let stale = 0;
for (const [label, file] of LEGACY_LOCKS) {
  if (fs.existsSync(file)) {
    console.error(`[FAIL] 检测到残留旧锁文件: ${label}（已统一为根 Cargo.lock，请删除）`);
    stale += 1;
  }
}
if (stale > 0) process.exit(1);

const text = fs.readFileSync(ROOT_LOCK, 'utf8');
const pkgCount = (text.match(/^\[\[package\]\]/gm) || []).length;
console.log(`根 Cargo.lock: ${pkgCount} 个包（server-rs + src-tauri + crates/* 单锁同源）`);
console.log('[ OK ] 单一 Workspace 根锁，零双锁漂移');
