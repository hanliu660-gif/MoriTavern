#!/usr/bin/env node
/**
 * patch-ios-plist.mjs — iOS Info.plist 幂等补丁 & Cargo.toml staticlib 临时切换脚本（纯 Node 零依赖）。
 *
 * 用法：
 *   node tools/ci/patch-ios-plist.mjs [--plist <path>]
 *   node tools/ci/patch-ios-plist.mjs --enable-staticlib <Cargo.toml>
 *   node tools/ci/patch-ios-plist.mjs --restore-staticlib <Cargo.toml>
 *
 * 说明：
 *   - 仅当未传任何动作参数时默认修补 `src-tauri/gen/apple/MoriTavern_iOS/Info.plist`。
 *   - 补丁保证：
 *     1. `NSAppTransportSecurity.NSAllowsLocalNetworking = true`（允许 WKWebView 访问本地 127.0.0.1 内嵌服务）
 *     2. `UIFileSharingEnabled = true` 与 `LSSupportsOpeningDocumentsInPlace = true`（在 Apple 文件 App 暴露 Documents/）
 *     3. `ITSAppUsesNonExemptEncryption = false`（简化后续 TestFlight 提审）
 *   - `staticlib` 仅在 CI 构建 iOS 期间临时开启，通过构建脚本 EXIT trap 还原，避免 Windows 构建产生 266MB `.lib`。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const DEFAULT_PLIST_PATH = 'src-tauri/gen/apple/MoriTavern_iOS/Info.plist';

const REQUIRED_ROOT_BOOLEANS = [
  { key: 'UIFileSharingEnabled', value: true },
  { key: 'LSSupportsOpeningDocumentsInPlace', value: true },
  { key: 'ITSAppUsesNonExemptEncryption', value: false },
];

const XML_TOKEN_RE = /<!--[\s\S]*?-->|<(\/?)([A-Za-z][A-Za-z0-9_:-]*)(?:\s[^<>]*?)?(\/?)>/g;

/**
 * 扫描指定区间的 XML 标签与注释 token（跳过 `<?xml?>` 与 `<!DOCTYPE>`）。
 */
function scanXmlTokens(src, startOffset = 0, endOffset = src.length) {
  const slice = src.slice(startOffset, endOffset);
  const tokens = [];
  XML_TOKEN_RE.lastIndex = 0;
  let match;
  while ((match = XML_TOKEN_RE.exec(slice)) !== null) {
    const raw = match[0];
    if (raw.startsWith('<!--')) {
      tokens.push({
        start: startOffset + match.index,
        end: startOffset + match.index + raw.length,
        isComment: true,
        closing: false,
        selfClosing: false,
        tag: '',
      });
      continue;
    }
    tokens.push({
      start: startOffset + match.index,
      end: startOffset + match.index + raw.length,
      isComment: false,
      closing: match[1] === '/',
      selfClosing: match[3] === '/',
      tag: match[2],
    });
  }
  return tokens;
}

/**
 * 读取给定偏移处所在行的前导缩进（仅当该行在 index 之前全是空白时返回）。
 */
function lineIndentAt(src, index) {
  const lastNl = src.lastIndexOf('\n', index - 1);
  const lineStart = lastNl === -1 ? 0 : lastNl + 1;
  const prefix = src.slice(lineStart, index);
  return /^[ \t]*$/.test(prefix) ? prefix : '';
}

/**
 * 查找 `<plist>` 根元素内的顶层 `<dict>` 区间。
 */
function findRootDict(src) {
  const tokens = scanXmlTokens(src);
  let insidePlist = false;
  let rootOpen = null;
  let depth = 0;

  for (const tok of tokens) {
    if (tok.isComment) continue;
    if (!insidePlist) {
      if (!tok.closing && !tok.selfClosing && tok.tag === 'plist') {
        insidePlist = true;
      }
      continue;
    }
    if (!rootOpen) {
      if (tok.closing && tok.tag === 'plist') break;
      if (!tok.closing && tok.tag === 'dict') {
        rootOpen = tok;
        if (tok.selfClosing) {
          return {
            openStart: tok.start,
            openEnd: tok.end,
            closeStart: tok.end,
            closeEnd: tok.end,
            selfClosing: true,
          };
        }
        depth = 1;
      }
      continue;
    }
    if (tok.tag === 'dict') {
      if (tok.closing) {
        depth -= 1;
        if (depth === 0) {
          return {
            openStart: rootOpen.start,
            openEnd: rootOpen.end,
            closeStart: tok.start,
            closeEnd: tok.end,
            selfClosing: false,
          };
        }
      } else if (!tok.selfClosing) {
        depth += 1;
      }
    }
  }

  if (!insidePlist) {
    throw new Error('Invalid Info.plist: missing <plist> root element');
  }
  throw new Error('Invalid Info.plist: missing or unclosed root <dict> element');
}

/**
 * 解析某个 `<dict>...</dict>` 内部直接子级 `<key>` 及其紧邻值元素的位置。
 */
function parseDictEntries(src, innerStart, innerEnd) {
  const tokens = scanXmlTokens(src, innerStart, innerEnd).filter((t) => !t.isComment);
  const entries = new Map();
  let i = 0;
  let depth = 0;

  while (i < tokens.length) {
    const tok = tokens[i];
    if (depth === 0 && !tok.closing && !tok.selfClosing && tok.tag === 'key') {
      const closeKey = tokens[i + 1];
      if (!closeKey || !closeKey.closing || closeKey.tag !== 'key') {
        throw new Error('Invalid Info.plist: unclosed <key> element');
      }
      const keyName = src.slice(tok.end, closeKey.start).trim();
      const valOpen = tokens[i + 2];
      if (!valOpen || valOpen.closing) {
        throw new Error(`Invalid Info.plist: missing value for key "${keyName}"`);
      }

      if (valOpen.selfClosing) {
        if (!entries.has(keyName)) {
          entries.set(keyName, {
            key: keyName,
            keyStart: tok.start,
            keyEnd: closeKey.end,
            valueStart: valOpen.start,
            valueEnd: valOpen.end,
            valueTag: valOpen.tag,
            valueSelfClosing: true,
            valueInnerStart: valOpen.end,
            valueInnerEnd: valOpen.end,
          });
        }
        i += 3;
        continue;
      }

      let valDepth = 1;
      let j = i + 3;
      while (j < tokens.length && valDepth > 0) {
        const cur = tokens[j];
        if (cur.closing) {
          valDepth -= 1;
        } else if (!cur.selfClosing) {
          valDepth += 1;
        }
        if (valDepth === 0) break;
        j += 1;
      }
      if (valDepth !== 0 || j >= tokens.length) {
        throw new Error(`Invalid Info.plist: unclosed <${valOpen.tag}> for key "${keyName}"`);
      }
      const valClose = tokens[j];
      if (!entries.has(keyName)) {
        entries.set(keyName, {
          key: keyName,
          keyStart: tok.start,
          keyEnd: closeKey.end,
          valueStart: valOpen.start,
          valueEnd: valClose.end,
          valueTag: valOpen.tag,
          valueSelfClosing: false,
          valueInnerStart: valOpen.end,
          valueInnerEnd: valClose.start,
        });
      }
      i = j + 1;
      continue;
    }

    if (tok.closing) {
      depth = Math.max(0, depth - 1);
    } else if (!tok.selfClosing) {
      depth += 1;
    }
    i += 1;
  }

  return entries;
}

/**
 * 构造在某个 `</dict>` 之前插入块的替换描述（保持原有缩进与换行风格）。
 */
function makeDictCloseInsertion(src, innerStart, innerEnd, closeIndent, linesBlock, eol) {
  const lastNl = src.lastIndexOf('\n', innerEnd - 1);
  if (lastNl >= innerStart) {
    const tail = src.slice(lastNl + 1, innerEnd);
    if (/^[ \t]*$/.test(tail)) {
      return {
        start: lastNl + 1,
        end: lastNl + 1,
        text: `${linesBlock}${eol}`,
      };
    }
  }
  return {
    start: innerEnd,
    end: innerEnd,
    text: `${eol}${linesBlock}${eol}${closeIndent}`,
  };
}

/**
 * 幂等修补 iOS Info.plist XML，确保本地回环网络、文件共享与非豁免加密声明到位。
 */
export function patchInfoPlist(xml) {
  if (typeof xml !== 'string') {
    throw new TypeError('patchInfoPlist expects a string');
  }
  const eol = xml.includes('\r\n') ? '\r\n' : '\n';

  let working = xml;
  let rootDict = findRootDict(working);
  if (rootDict.selfClosing) {
    const closeIndent = lineIndentAt(working, rootDict.openStart);
    working =
      working.slice(0, rootDict.openStart) +
      `<dict>${eol}${closeIndent}</dict>` +
      working.slice(rootDict.openEnd);
    rootDict = findRootDict(working);
  }

  const rootCloseIndent = lineIndentAt(working, rootDict.closeStart);
  const rootEntries = parseDictEntries(working, rootDict.openEnd, rootDict.closeStart);

  let rootChildIndent = `${rootCloseIndent}\t`;
  for (const entry of rootEntries.values()) {
    const detected = lineIndentAt(working, entry.keyStart);
    if (detected.length > rootCloseIndent.length || detected.length > 0) {
      rootChildIndent = detected;
      break;
    }
  }
  const indentStep =
    rootChildIndent.startsWith(rootCloseIndent) && rootChildIndent.length > rootCloseIndent.length
      ? rootChildIndent.slice(rootCloseIndent.length)
      : '\t';

  const edits = [];
  const rootInsertBlocks = [];

  // 1. NSAppTransportSecurity -> NSAllowsLocalNetworking = true
  const atsEntry = rootEntries.get('NSAppTransportSecurity');
  if (!atsEntry) {
    const nestedIndent = `${rootChildIndent}${indentStep}`;
    rootInsertBlocks.push(
      [
        `${rootChildIndent}<key>NSAppTransportSecurity</key>`,
        `${rootChildIndent}<dict>`,
        `${nestedIndent}<key>NSAllowsLocalNetworking</key>`,
        `${nestedIndent}<true/>`,
        `${rootChildIndent}</dict>`,
      ].join(eol),
    );
  } else if (atsEntry.valueTag !== 'dict') {
    throw new Error(
      `Invalid Info.plist: NSAppTransportSecurity must be <dict>, found <${atsEntry.valueTag}>`,
    );
  } else if (atsEntry.valueSelfClosing) {
    const atsCloseIndent = lineIndentAt(working, atsEntry.valueStart) || rootChildIndent;
    const nestedIndent = `${atsCloseIndent}${indentStep}`;
    edits.push({
      start: atsEntry.valueStart,
      end: atsEntry.valueEnd,
      text: [
        '<dict>',
        `${nestedIndent}<key>NSAllowsLocalNetworking</key>`,
        `${nestedIndent}<true/>`,
        `${atsCloseIndent}</dict>`,
      ].join(eol),
    });
  } else {
    const atsEntries = parseDictEntries(working, atsEntry.valueInnerStart, atsEntry.valueInnerEnd);
    const localNet = atsEntries.get('NSAllowsLocalNetworking');
    if (!localNet) {
      const atsCloseIndent = lineIndentAt(working, atsEntry.valueInnerEnd) || rootChildIndent;
      let nestedIndent = `${atsCloseIndent}${indentStep}`;
      for (const sub of atsEntries.values()) {
        const detected = lineIndentAt(working, sub.keyStart);
        if (detected.length > atsCloseIndent.length || detected.length > 0) {
          nestedIndent = detected;
          break;
        }
      }
      const block = [
        `${nestedIndent}<key>NSAllowsLocalNetworking</key>`,
        `${nestedIndent}<true/>`,
      ].join(eol);
      edits.push(
        makeDictCloseInsertion(
          working,
          atsEntry.valueInnerStart,
          atsEntry.valueInnerEnd,
          atsCloseIndent,
          block,
          eol,
        ),
      );
    } else if (localNet.valueTag !== 'true') {
      edits.push({
        start: localNet.valueStart,
        end: localNet.valueEnd,
        text: '<true/>',
      });
    }
  }

  // 2. 顶层布尔键：UIFileSharingEnabled / LSSupportsOpeningDocumentsInPlace / ITSAppUsesNonExemptEncryption
  for (const { key, value } of REQUIRED_ROOT_BOOLEANS) {
    const expectedTag = value ? 'true' : 'false';
    const existing = rootEntries.get(key);
    if (!existing) {
      rootInsertBlocks.push(
        `${rootChildIndent}<key>${key}</key>${eol}${rootChildIndent}<${expectedTag}/>`,
      );
    } else if (existing.valueTag !== expectedTag) {
      edits.push({
        start: existing.valueStart,
        end: existing.valueEnd,
        text: `<${expectedTag}/>`,
      });
    }
  }

  if (rootInsertBlocks.length > 0) {
    edits.push(
      makeDictCloseInsertion(
        working,
        rootDict.openEnd,
        rootDict.closeStart,
        rootCloseIndent,
        rootInsertBlocks.join(eol),
        eol,
      ),
    );
  }

  if (edits.length === 0) {
    return working;
  }

  edits.sort((a, b) => b.start - a.start || b.end - a.end);
  let output = working;
  for (const edit of edits) {
    output = output.slice(0, edit.start) + edit.text + output.slice(edit.end);
  }
  return output;
}

/**
 * 内部辅助：定位 `[lib]` 段落下的 `crate-type = [...]` 行并执行转换。
 */
function transformLibCrateTypes(toml, mutateTypes) {
  if (typeof toml !== 'string') {
    throw new TypeError('Cargo.toml content must be a string');
  }
  const parts = toml.split(/(\r?\n)/);
  let inLibSection = false;
  let foundCrateType = false;

  for (let i = 0; i < parts.length; i += 2) {
    const line = parts[i];
    if (/^\s*\[.*\]\s*(?:#.*)?$/.test(line)) {
      inLibSection = /^\s*\[lib\]\s*(?:#.*)?$/.test(line);
      continue;
    }
    if (!inLibSection) continue;

    const crateTypeMatch = line.match(/^(\s*crate-type\s*=\s*)\[([^\]]*)\](\s*(?:#.*)?)$/);
    if (!crateTypeMatch) continue;

    foundCrateType = true;
    const [, prefix, rawBody, suffix] = crateTypeMatch;
    const current = [];
    const itemRe = /"([^"]+)"|'([^']+)'/g;
    let m;
    while ((m = itemRe.exec(rawBody)) !== null) {
      current.push(m[1] ?? m[2]);
    }
    const next = mutateTypes(current);
    if (next === null) {
      return toml;
    }
    parts[i] = `${prefix}[${next.map((t) => `"${t}"`).join(', ')}]${suffix}`;
    return parts.join('');
  }

  if (!foundCrateType) {
    throw new Error('Could not find crate-type = [...] under [lib] in Cargo.toml');
  }
  return toml;
}

/**
 * 临时为 `[lib]` 启用 `"staticlib"`（iOS Xcode 链接必需；幂等）。
 */
export function enableStaticlib(toml) {
  return transformLibCrateTypes(toml, (types) => {
    if (types.includes('staticlib')) return null;
    return ['staticlib', ...types];
  });
}

/**
 * 从 `[lib]` 移除 `"staticlib"`，恢复 Windows/桌面默认配置（幂等）。
 */
export function restoreStaticlib(toml) {
  return transformLibCrateTypes(toml, (types) => {
    if (!types.includes('staticlib')) return null;
    const filtered = types.filter((t) => t !== 'staticlib');
    if (filtered.length === 0) {
      throw new Error('Refusing to remove the only crate-type from [lib]');
    }
    return filtered;
  });
}

/**
 * 解析命令行参数。
 */
export function parseArgs(argv) {
  const opts = {
    plistPath: null,
    enableStaticlibPath: null,
    restoreStaticlibPath: null,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      opts.help = true;
      continue;
    }
    if (arg === '--plist') {
      const value = argv[++i];
      if (!value) throw new Error('Missing path argument after --plist');
      opts.plistPath = value;
      continue;
    }
    if (arg === '--enable-staticlib') {
      const value = argv[++i];
      if (!value) throw new Error('Missing path argument after --enable-staticlib');
      opts.enableStaticlibPath = value;
      continue;
    }
    if (arg === '--restore-staticlib') {
      const value = argv[++i];
      if (!value) throw new Error('Missing path argument after --restore-staticlib');
      opts.restoreStaticlibPath = value;
      continue;
    }
    throw new Error(`Unknown argument: ${arg}`);
  }

  if (opts.enableStaticlibPath && opts.restoreStaticlibPath) {
    throw new Error('Cannot specify both --enable-staticlib and --restore-staticlib');
  }

  if (!opts.help && !opts.plistPath && !opts.enableStaticlibPath && !opts.restoreStaticlibPath) {
    opts.plistPath = DEFAULT_PLIST_PATH;
  }

  return opts;
}

function runCli(argv) {
  const opts = parseArgs(argv);
  if (opts.help) {
    console.log(
      [
        'Usage:',
        `  node tools/ci/patch-ios-plist.mjs [--plist <path>]  (default: ${DEFAULT_PLIST_PATH})`,
        '  node tools/ci/patch-ios-plist.mjs --enable-staticlib <Cargo.toml>',
        '  node tools/ci/patch-ios-plist.mjs --restore-staticlib <Cargo.toml>',
      ].join('\n'),
    );
    return;
  }

  if (opts.enableStaticlibPath) {
    const abs = path.resolve(opts.enableStaticlibPath);
    const before = fs.readFileSync(abs, 'utf8');
    const after = enableStaticlib(before);
    if (after !== before) {
      fs.writeFileSync(abs, after, 'utf8');
      console.log(`[patch-ios-plist] Enabled staticlib in ${opts.enableStaticlibPath}`);
    } else {
      console.log(`[patch-ios-plist] staticlib already enabled in ${opts.enableStaticlibPath}`);
    }
  }

  if (opts.restoreStaticlibPath) {
    const abs = path.resolve(opts.restoreStaticlibPath);
    const before = fs.readFileSync(abs, 'utf8');
    const after = restoreStaticlib(before);
    if (after !== before) {
      fs.writeFileSync(abs, after, 'utf8');
      console.log(`[patch-ios-plist] Restored Cargo.toml (removed staticlib) in ${opts.restoreStaticlibPath}`);
    } else {
      console.log(`[patch-ios-plist] staticlib already absent in ${opts.restoreStaticlibPath}`);
    }
  }

  if (opts.plistPath) {
    const abs = path.resolve(opts.plistPath);
    const before = fs.readFileSync(abs, 'utf8');
    const after = patchInfoPlist(before);
    if (after !== before) {
      fs.writeFileSync(abs, after, 'utf8');
      console.log(`[patch-ios-plist] Patched Info.plist: ${opts.plistPath}`);
    } else {
      console.log(`[patch-ios-plist] Info.plist already up to date: ${opts.plistPath}`);
    }
  }
}

const isMain = (() => {
  if (!process.argv[1]) return false;
  const a = path.resolve(process.argv[1]);
  const b = path.resolve(fileURLToPath(import.meta.url));
  return process.platform === 'win32' ? a.toLowerCase() === b.toLowerCase() : a === b;
})();

if (isMain) {
  try {
    runCli(process.argv.slice(2));
  } catch (err) {
    console.error(`[patch-ios-plist] ERROR: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}
