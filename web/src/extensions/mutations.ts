import { askConfirm } from '../composables/useFeedback';
import { createMemory, listMemories, updateMemory } from '../api/memory';
import { saveCharacterWorldEntries, saveWorldBookEntries } from '../api/worldbooks';
import type { useAppStore } from '../store';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import type { PluginAction } from './contract';
import { activeSession, boundEntries, storyCurrent, type StoryTarget } from './context';
import { variableChange } from './variables';

export type Change = Exclude<PluginAction, {
  type: 'model.generate' | 'media.pick' | 'ui.toast' | 'ui.dialog' | 'plugin.uninstall';
}>;

function changed(): never {
  throw new Error('插件、当前对象或原内容已经变化，请重新打开后再试。');
}

function review(title: string, before: string, after: string): string {
  return [title, '原内容', before || '（空）', '改为', after || '（清空）'].join('\n');
}

function plain(text: string) {
  // A plugin cannot use an approved text edit to introduce active card content.
  if (/<\s*(?:script|iframe|object|embed|svg|link|style|meta|base)\b|<[^>]*(?:\bon\w+\s*=|(?:src|href|style)\s*=)|javascript\s*:/i.test(text)) {
    throw new Error('插件只能提交纯文本。互动脚本请通过角色卡授权入口管理。');
  }
  return text;
}

export async function applyChange(
  name: string, op: Change, app: ReturnType<typeof useAppStore>, t: StoryTarget,
  authorized: () => Promise<boolean>,
): Promise<boolean> {
  function current() {
    if (!storyCurrent(app, t) || app.generating || app.chatUnavailable || app.currentCharacter?.id !== t.characterId) changed();
  }
  current();
  const cid = t.characterId;
  if (!cid) throw new Error('请先选择角色。');
  const session = activeSession(app, t);
  const target = [app.currentCharacter?.chara_name || app.currentCharacter?.name, session?.title].filter(Boolean).join(' · ');
  async function approve(message: string) {
    current();
    if (!await askConfirm({
      title: '允许插件修改资料？', message: [name, target, '', message].join('\n'),
      confirmText: '确认修改', cancelText: '取消', danger: true,
    })) return false;
    current();
    if (!await authorized()) changed();
    current();
    return true;
  }

  switch (op.type) {
    case 'chat.draft': {
      if (t.sessionId && !session) changed();
      const drafts = useComposerDraftsStore();
      const draft = drafts.chatDraft(cid, t.sessionId, false);
      const original = draft.text;
      if (draft.sending) changed();
      if (!await approve(review('替换输入框草稿', original, plain(op.text)))) return false;
      if (draft.sending || draft.text !== original || draft !== drafts.chatDraft(cid, t.sessionId, false)) changed();
      drafts.setChatText(draft, op.text);
      return true;
    }
    case 'chat.edit': {
      if (!session || !Number.isSafeInteger(op.id) || op.id < 1) changed();
      const row = app.messages.slice(-100).find(item => item.id === op.id);
      if (!row || row.streaming || row.role === 'system') changed();
      const original = row.content;
      if (!await approve(review('修改第 ' + row.id + ' 号消息', original, plain(op.text)))) return false;
      if (row.content !== original || !app.messages.slice(-100).includes(row)) changed();
      await app.updateMessage(row.id, op.text);
      if (storyCurrent(app, t) && row.content !== op.text) changed();
      return true;
    }
    case 'character.update': {
      const record = app.currentCharacter;
      if (!record) changed();
      const patch = op.patch;
      const changes: { chara_name?: string; description?: string; first_mes?: string } = {};
      const details: string[] = [];
      const values = () => [record.chara_name, record.description, record.first_mes];
      const old = values();
      if (patch.name !== undefined) details.push(review('角色名', record.chara_name, changes.chara_name = plain(patch.name)));
      if (patch.description !== undefined) details.push(review('角色简介', record.description, changes.description = plain(patch.description)));
      if (patch.firstMes !== undefined) details.push(review('开场白', record.first_mes ?? '', changes.first_mes = plain(patch.firstMes)));
      if (!details.length) changed();
      if (!await approve(details.join('\n\n'))) return false;
      if (record !== app.currentCharacter || values().some((v, i) => v !== old[i])) changed();
      await app.updateCharacterPrompt(cid, changes);
      return true;
    }
    case 'memory.add': {
      if (!await approve('添加角色记忆\n' + plain(op.text))) return false;
      await createMemory(cid, op.text);
      return true;
    }
    case 'memory.update': {
      const find = async () => (await listMemories(cid)).find(row => row.character_id === cid && String(row.id) === op.id);
      const row = await find();
      if (!row) changed();
      if (!await approve(review('修改角色记忆', row.content, plain(op.text)))) return false;
      const latest = await find();
      current();
      if (!latest || latest.content !== row.content || latest.updated_at !== row.updated_at) changed();
      await updateMemory(row.id, { content: op.text });
      return true;
    }
    case 'worldbook.update': {
      const find = async () => (await boundEntries(cid)).find(e => e.item.id === op.id);
      const entry = await find();
      if (!entry) changed();
      if (!await approve(review('修改世界书 · ' + entry.item.title, entry.item.content, plain(op.text)))) return false;
      const latest = await find();
      current();
      if (!latest || JSON.stringify(entry.original) !== JSON.stringify(latest.original)) changed();
      const patch = [{ ...latest.original, content: op.text }];
      if (latest.book) await saveWorldBookEntries(latest.book, patch);
      else {
        await saveCharacterWorldEntries(cid, patch);
        await app.refreshCharacterScripts(cid);
      }
      return true;
    }
    case 'variables.set': {
      if (!session) changed();
      return variableChange(app, t, op.key, op.value, approve);
    }
  }
}
