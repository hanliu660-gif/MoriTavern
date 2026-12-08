import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  DEFAULT_PLIST_PATH,
  enableStaticlib,
  parseArgs,
  patchInfoPlist,
  restoreStaticlib,
} from './patch-ios-plist.mjs';

const FRESH_PLIST = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
\t<key>CFBundleDevelopmentRegion</key>
\t<string>$(DEVELOPMENT_LANGUAGE)</string>
\t<key>CFBundleDisplayName</key>
\t<string>MoriTavern</string>
\t<key>CFBundleExecutable</key>
\t<string>$(EXECUTABLE_NAME)</string>
\t<key>UISupportedInterfaceOrientations</key>
\t<array>
\t\t<string>UIInterfaceOrientationPortrait</string>
\t</array>
</dict>
</plist>
`;

const EXISTING_ATS_PLIST = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDisplayName</key>
  <string>MoriTavern</string>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsArbitraryLoads</key>
    <false/>
    <key>NSExceptionDomains</key>
    <dict>
      <key>example.com</key>
      <dict>
        <key>NSIncludesSubdomains</key>
        <true/>
      </dict>
    </dict>
  </dict>
</dict>
</plist>
`;

function countOccurrences(haystack, needle) {
  return haystack.split(needle).length - 1;
}

test('patchInfoPlist inserts all required keys into a fresh Info.plist', () => {
  const patched = patchInfoPlist(FRESH_PLIST);

  assert.match(
    patched,
    /<key>NSAppTransportSecurity<\/key>\s*<dict>\s*<key>NSAllowsLocalNetworking<\/key>\s*<true\/>\s*<\/dict>/,
  );
  assert.match(patched, /<key>UIFileSharingEnabled<\/key>\s*<true\/>/);
  assert.match(patched, /<key>LSSupportsOpeningDocumentsInPlace<\/key>\s*<true\/>/);
  assert.match(patched, /<key>ITSAppUsesNonExemptEncryption<\/key>\s*<false\/>/);

  // 保留原有键与结构
  assert.match(patched, /<key>CFBundleDisplayName<\/key>\s*<string>MoriTavern<\/string>/);
  assert.match(patched, /<key>UISupportedInterfaceOrientations<\/key>/);
  assert.equal(countOccurrences(patched, '<key>NSAppTransportSecurity</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>NSAllowsLocalNetworking</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>UIFileSharingEnabled</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>LSSupportsOpeningDocumentsInPlace</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>ITSAppUsesNonExemptEncryption</key>'), 1);
});

test('patchInfoPlist merges NSAllowsLocalNetworking into an existing NSAppTransportSecurity dict', () => {
  const patched = patchInfoPlist(EXISTING_ATS_PLIST);

  // 保留已有 ATS 键与嵌套 NSExceptionDomains
  assert.match(patched, /<key>NSAllowsArbitraryLoads<\/key>\s*<false\/>/);
  assert.match(patched, /<key>NSExceptionDomains<\/key>/);
  assert.match(patched, /<key>example\.com<\/key>/);
  assert.match(patched, /<key>NSAllowsLocalNetworking<\/key>\s*<true\/>/);

  // 绝不重复创建 NSAppTransportSecurity
  assert.equal(countOccurrences(patched, '<key>NSAppTransportSecurity</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>NSAllowsLocalNetworking</key>'), 1);

  // 同时补齐其余三个顶层键，并沿用 2 空格缩进
  assert.ok(patched.includes('  <key>UIFileSharingEnabled</key>\n  <true/>'));
  assert.ok(patched.includes('  <key>LSSupportsOpeningDocumentsInPlace</key>\n  <true/>'));
  assert.ok(patched.includes('  <key>ITSAppUsesNonExemptEncryption</key>\n  <false/>'));
  assert.ok(patched.includes('    <key>NSAllowsLocalNetworking</key>\n    <true/>'));
});

test('patchInfoPlist updates conflicting boolean values and self-closing ATS <dict/> in place', () => {
  const conflicting = `<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
\t<key>NSAppTransportSecurity</key>
\t<dict/>
\t<key>UIFileSharingEnabled</key>
\t<false/>
\t<key>LSSupportsOpeningDocumentsInPlace</key>
\t<false/>
\t<key>ITSAppUsesNonExemptEncryption</key>
\t<true/>
</dict>
</plist>
`;

  const patched = patchInfoPlist(conflicting);
  assert.match(
    patched,
    /<key>NSAppTransportSecurity<\/key>\s*<dict>\s*<key>NSAllowsLocalNetworking<\/key>\s*<true\/>\s*<\/dict>/,
  );
  assert.match(patched, /<key>UIFileSharingEnabled<\/key>\s*<true\/>/);
  assert.match(patched, /<key>LSSupportsOpeningDocumentsInPlace<\/key>\s*<true\/>/);
  assert.match(patched, /<key>ITSAppUsesNonExemptEncryption<\/key>\s*<false\/>/);

  assert.equal(countOccurrences(patched, '<key>NSAppTransportSecurity</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>UIFileSharingEnabled</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>LSSupportsOpeningDocumentsInPlace</key>'), 1);
  assert.equal(countOccurrences(patched, '<key>ITSAppUsesNonExemptEncryption</key>'), 1);

  // 再测 NSAllowsLocalNetworking 原本为 <false/> 时原地改为 <true/>
  const atsFalse = patched.replace(
    '<key>NSAllowsLocalNetworking</key>\n\t\t<true/>',
    '<key>NSAllowsLocalNetworking</key>\n\t\t<false/>',
  );
  const fixed = patchInfoPlist(atsFalse);
  assert.equal(fixed, patched);
});

test('patchInfoPlist is strictly idempotent and preserves CRLF line endings', () => {
  const onceFresh = patchInfoPlist(FRESH_PLIST);
  const twiceFresh = patchInfoPlist(onceFresh);
  assert.equal(twiceFresh, onceFresh, 'fresh plist second pass must be byte-identical');

  const onceMerged = patchInfoPlist(EXISTING_ATS_PLIST);
  const twiceMerged = patchInfoPlist(onceMerged);
  assert.equal(twiceMerged, onceMerged, 'merged ATS plist second pass must be byte-identical');

  const crlfInput = FRESH_PLIST.replace(/\n/g, '\r\n');
  const crlfOnce = patchInfoPlist(crlfInput);
  assert.ok(!/(?<!\r)\n/.test(crlfOnce), 'CRLF input must not get mixed LF line endings');
  assert.equal(patchInfoPlist(crlfOnce), crlfOnce, 'CRLF second pass must be byte-identical');
});

test('patchInfoPlist throws on malformed plist XML', () => {
  assert.throws(() => patchInfoPlist('<not-a-plist/>'), /missing <plist>/);
  assert.throws(() => patchInfoPlist('<plist version="1.0"></plist>'), /root <dict>/);
});

test('enableStaticlib and restoreStaticlib roundtrip cleanly and idempotently', () => {
  const sampleToml = [
    '[package]',
    'name = "mori-desktop"',
    '',
    '[lib]',
    'name = "mori_desktop_lib"',
    '# 去掉 iOS 专属 staticlib',
    'crate-type = ["cdylib", "rlib"]',
    '',
    '[[bin]]',
    'name = "mori-desktop"',
    'path = "src/main.rs"',
    '',
  ].join('\n');

  const enabled = enableStaticlib(sampleToml);
  assert.ok(enabled.includes('crate-type = ["staticlib", "cdylib", "rlib"]'));
  assert.equal(enableStaticlib(enabled), enabled, 'enableStaticlib must be idempotent');

  const restored = restoreStaticlib(enabled);
  assert.equal(restored, sampleToml, 'restoreStaticlib(enableStaticlib(x)) must match original byte-for-byte');
  assert.equal(restoreStaticlib(restored), restored, 'restoreStaticlib must be idempotent');

  // CRLF 保持
  const crlfToml = sampleToml.replace(/\n/g, '\r\n');
  const crlfEnabled = enableStaticlib(crlfToml);
  assert.ok(!/(?<!\r)\n/.test(crlfEnabled));
  assert.equal(restoreStaticlib(crlfEnabled), crlfToml);

  // 针对真实仓库 src-tauri/Cargo.toml 做只读内存往返验证
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
  const realCargoToml = fs.readFileSync(path.join(repoRoot, 'src-tauri/Cargo.toml'), 'utf8');
  const realEnabled = enableStaticlib(realCargoToml);
  assert.ok(realEnabled.includes('crate-type = ["staticlib", "cdylib", "rlib"]'));
  assert.equal(restoreStaticlib(realEnabled), realCargoToml);
});

test('enableStaticlib throws if [lib] crate-type is missing', () => {
  assert.throws(
    () => enableStaticlib('[package]\nname = "demo"\n\n[[bin]]\nname = "demo"\n'),
    /Could not find crate-type/,
  );
});

test('parseArgs handles defaults, standalone staticlib modes, and invalid combos', () => {
  assert.deepEqual(parseArgs([]), {
    plistPath: DEFAULT_PLIST_PATH,
    enableStaticlibPath: null,
    restoreStaticlibPath: null,
    help: false,
  });

  assert.deepEqual(parseArgs(['--enable-staticlib', 'src-tauri/Cargo.toml']), {
    plistPath: null,
    enableStaticlibPath: 'src-tauri/Cargo.toml',
    restoreStaticlibPath: null,
    help: false,
  });

  assert.deepEqual(parseArgs(['--restore-staticlib', 'src-tauri/Cargo.toml']), {
    plistPath: null,
    enableStaticlibPath: null,
    restoreStaticlibPath: 'src-tauri/Cargo.toml',
    help: false,
  });

  assert.deepEqual(parseArgs(['--plist', 'custom/Info.plist']), {
    plistPath: 'custom/Info.plist',
    enableStaticlibPath: null,
    restoreStaticlibPath: null,
    help: false,
  });

  assert.throws(
    () => parseArgs(['--enable-staticlib', 'a', '--restore-staticlib', 'b']),
    /Cannot specify both/,
  );
  assert.throws(() => parseArgs(['--unknown']), /Unknown argument/);
});
