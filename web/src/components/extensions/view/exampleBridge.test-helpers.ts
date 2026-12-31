import { runInNewContext } from 'node:vm';
import bridge from '../../../../../server-rs/src/mori_plugin/bridge.js?raw';
import type { RuntimeInput, RuntimeReply } from '../../../extensions/contract';
import { officialExamples } from '../../../extensions/examples';

/** 测试只装载随仓库分发的内置示例。传入的参数一律当作数据。 */
export function runExample(input: RuntimeInput): RuntimeReply {
  const demo = officialExamples().find(ex => ex.id === input.manifest.id);
  const source = demo?.files.find(file => file.path === 'main.js')?.text;
  if (!source) throw new Error('示例入口缺失');
  const out = runInNewContext('(' + bridge + ')(input, function(mori) {"use strict";\n' + source + '\n})',
    { input }, { timeout: 800 });
  return JSON.parse(JSON.stringify(out));
}
