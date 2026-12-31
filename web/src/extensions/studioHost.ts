import { saveBinaryFile } from '../exportFile';
import { pluginApi } from './api';
import { archiveBytes } from './binary';
import type { InspectedPackage, HostContext, PackageFile, PluginManifest, StoryMessage } from './contract';
import { exampleCatalog } from './examples/catalog';
import { proposeEdits } from './model';
import { assertReply } from './permissions';
import type { PreviewRequest, StudioHost } from './studio-contract';

interface Simulation {
  id: string;
  character: number;
  session: number;
  messages: number;
}

function simulate(manifest: PluginManifest, req: PreviewRequest, previous?: Simulation) {
  const next: Simulation = previous && req.storage && previous.id === manifest.id
    ? { ...previous } : { id: manifest.id, character: 0, session: 0, messages: 2 };
  if (req.event.type === 'character') next.character++;
  if (req.event.type === 'session' || req.event.type === 'character') {
    next.session++;
    next.messages = 2;
  }
  if (req.event.type === 'message') next.messages++;
  const permissions = new Set(manifest.permissions);
  const context: HostContext = {
    appearance: { dark: req.appearance?.dark ?? false, mobile: req.appearance?.mobile ?? false, theme: 'preview' },
  };
  const name = next.character % 2 ? '亭安' : '林舟';
  if (permissions.has('character.read')) {
    context.character = { id: 'mock-c' + next.character, name, description: '为灯塔送信的人。', firstMes: '要上船吗？' };
  }
  if (permissions.has('chat.read')) {
    context.session = { id: 'mock-s' + next.session, title: '雾港来信 · ' + (next.session + 1) };
    const lines = ['今天有回信吗？', '有一封蓝色的信，刚到码头。', '它写着什么？', '约我们在日落前到灯塔见面。'];
    const length = Math.min(100, next.messages);
    context.messages = Array.from({ length }, (_, i): StoryMessage => {
      const index = i + next.messages - length;
      return { id: index + 1, role: index % 2 ? 'assistant' : 'user', content: lines[index % lines.length] };
    });
  }
  if (permissions.has('worldbook.read')) context.entries = [{ id: 'mock-w', title: '灯塔', content: '港口东边有座白色灯塔。' }];
  if (permissions.has('memory.read')) context.memories = [{ id: 'mock-m', content: '约好一起去看海。' }];
  if (permissions.has('variables.read')) context.variables = { time: '黄昏', location: '雾港' };
  return { context, next };
}

/** Provides simulated snapshots and isolated calls only. No reader, account or live plugin state. */
export function createStudioHost(
  libraryId: string, live: () => boolean, install: (files: PackageFile[]) => Promise<boolean>,
): StudioHost {
  function check() {
    if (!live()) throw new Error('工作台已关闭或资料库已变更，请重新打开。');
  }
  let simulation: Simulation | undefined;
  let run = 0;
  let checked: InspectedPackage | undefined;
  function matches(file: PackageFile, index: number) {
    const old = checked?.files[index];
    return old?.path === file.path && old.text === file.text && old.base64 === file.base64;
  }
  async function inspect(files: PackageFile[]) {
    check();
    const inspected = await pluginApi.inspect({ files });
    check();
    checked = { ...inspected, files: inspected.files.map(file => ({ ...file })) };
    return inspected;
  }
  return {
    libraryId, examples: exampleCatalog(), inspect,
    async preview(req) {
      const serial = ++run;
      check();
      const { manifest } = checked && req.files.length === checked.files.length && req.files.every(matches)
        ? checked : await inspect(req.files);
      const { next, context } = simulate(manifest, req, simulation);
      const defaults = Object.fromEntries(Object.entries(manifest.settings).map(([key, spec]) => [key, spec.default]));
      const reply = await pluginApi.preview(req.files, req.event, context, req.storage ?? {}, req.settings ?? defaults);
      check();
      if (serial !== run) throw new Error('预览已经更新。');
      assertReply(manifest, reply, 'preview', req.event.type);
      simulation = next;
      return reply;
    },
    async propose(request, signal) {
      check();
      return proposeEdits(request, live, signal);
    },
    async pack(source) {
      const { files, digest, manifest } = await inspect(source);
      const pack = await pluginApi.pack(files);
      check();
      if (pack.digest !== digest) throw new Error('检查和打包的内容不一致，请重新检查。');
      const saved = await saveBinaryFile(manifest.id + '-' + manifest.version + '.moriplugin',
        archiveBytes(pack.archive), '森屿插件', ['moriplugin']);
      if (!saved.saved) throw new Error('已取消保存插件包。');
    },
    async install(files) {
      check();
      return install(files);
    },
  };
}
