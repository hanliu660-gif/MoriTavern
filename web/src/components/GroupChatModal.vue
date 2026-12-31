<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
import Icon from './reader/Icon.vue';
import { computed, defineAsyncComponent, onBeforeUnmount, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import {
  createGroupChat,
  deleteGroupChat,
  getSessionGroupChat,
  listGroupChats,
  updateGroupChat,
  type GroupChatConfig,
  type GroupChatListItem,
  type GroupGenerationMode,
  type GroupStrategy,
} from '../api/phase4';
import type { CharacterRecord } from '../api';
import { askConfirm, showToast } from '../composables/useFeedback';

const CharacterExtractModal = defineAsyncComponent(
  () => import('./character-hub/CharacterExtractModal.vue'),
);

const store = useAppStore();
const drafts = useComposerDraftsStore();
const { characters, currentSessionId, currentCharacterId, chatRevision } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
function close(): void {
  store.closeGroupChat();
}
useDialogFocus(modalMask, close);

type GroupTab = 'create' | 'list' | 'edit';
const activeTab = ref<GroupTab>('create');
const memberQuery = ref('');
const resultLimit = ref(6);
const groupQuery = ref('');
const tabs = computed(() => {
  const items: { id: GroupTab; title: string }[] = [
    { id: 'create', title: '新建群聊' },
    { id: 'list', title: '我的群聊' },
  ];
  if (currentGroup.value) items.push({ id: 'edit', title: '当前群聊' });
  return items;
});

const loading = ref(false);
const loadFailed = ref(false);
let request = 0;
let active = true;
const sameSelection = (revision: number) => active && revision === chatRevision.value;
const busy = ref(false);
const groups = ref<GroupChatListItem[]>([]);
const currentGroup = ref<GroupChatConfig | null>(null);

// 两个页面只复用排版。新建群聊不应继承当前群成员、场景或发言设置。
function groupDraft(source?: GroupChatConfig) {
  return {
    name: source?.name ?? '',
    memberIds: source ? [...source.member_ids] : [],
    mutedIds: source ? [...source.muted_ids] : [],
    strategy: source?.strategy ?? 'ensemble' as GroupStrategy,
    mode: source?.generation_mode ?? 'append_disabled' as GroupGenerationMode,
    stage: source?.stage_prompt ?? '',
    mergeBooks: source?.merge_worldbooks ?? true,
    greetingSource: 'auto' as 'auto' | 'member' | 'custom',
    greetingId: '',
    greeting: '',
  };
}
const newGroup = ref(groupDraft());
const editGroup = ref(groupDraft());
const editing = computed(() => activeTab.value === 'edit');
const form = computed(() => editing.value ? editGroup.value : newGroup.value);

const strategies: Record<GroupStrategy, [string, string]> = {
  ensemble: ['多人同场', '一条回复里可以有多个角色互动。'],
  natural: ['自然接话', '优先让你点名的角色接话，否则自动换人。'],
  round_robin: ['轮流发言', '按加入顺序接话，跳过仅作背景的角色。'],
  manual: ['指定发言', '聊天时，点选成员头像指定下一位发言人。'],
};
const modes: Record<GroupGenerationMode, [string, string]> = {
  append_disabled: ['全部角色卡', '一并使用仅作背景的角色设定。'],
  append: ['参与发言的角色卡', '跳过仅作背景的角色卡。'],
  swap: ['当前发言人的角色卡', '每轮只加载一张角色卡，节省上下文空间。'],
};
const extractModalOpen = ref(false);
// 转为单人聊：展开内联目标角色选择器（允许保留任意一位群成员）
const convertOpen = ref(false);
const keepCharacterId = ref('');

function onExtractedCharacter(ch: CharacterRecord): void {
  memberQuery.value = '';
  if (!form.value.memberIds.includes(ch.id)) {
    form.value.memberIds = [...form.value.memberIds, ch.id];
  }
}

const blocked = computed(() => busy.value || loading.value || loadFailed.value || store.generating || store.chatUnavailable);
const characterById = computed(() => new Map(characters.value.map(c => [c.id, c])));
const selectedCharacters = computed(() =>
  form.value.memberIds.map(id => characterById.value.get(id)).filter(c => c !== undefined),
);
const savedMembers = computed(() =>
  currentGroup.value?.member_ids.map(id => characterById.value.get(id)).filter(c => c !== undefined) ?? [],
);
const missingIds = computed(() => form.value.memberIds.filter(id => !characterById.value.has(id)));
function removeMissingMembers(): void {
  for (const id of missingIds.value) toggleMember(id);
}
const selection = computed(() => new Set(form.value.memberIds));
const available = computed(() => {
  const q = memberQuery.value.trim().toLowerCase();
  const ordered = [...selectedCharacters.value, ...characters.value.filter(c => !selection.value.has(c.id))];
  return ordered.filter(c => !q || [c.chara_name, c.name].some(name => name?.toLowerCase().includes(q)));
});
const shownCount = computed(() => Math.max(resultLimit.value, selectedCharacters.value.length));
const visibleGroups = computed(() => {
  const q = groupQuery.value.trim().toLowerCase();
  return groups.value.filter(g => !q || [g.name, ...g.members.flatMap(m => [m.name, m.chara_name])]
    .some(name => name?.toLowerCase().includes(q)));
});
const speaking = computed(() => form.value.memberIds.filter(id => !form.value.mutedIds.includes(id)));
const requirement = computed(() => {
  if (missingIds.value.length) return '请先处理缺失的成员卡';
  if (form.value.memberIds.length < 2) return form.value.memberIds.length ? '再选 1 位角色' : '至少选择 2 位角色';
  if (!speaking.value.length) return '至少让 1 位角色发言';
  return '';
});
watch(activeTab, () => {
  memberQuery.value = '';
  groupQuery.value = '';
  resultLimit.value = 6;
  convertOpen.value = false;
});
watch(memberQuery, () => { resultLimit.value = 6; });
watch(() => newGroup.value.memberIds, ids => {
  if (!ids.includes(newGroup.value.greetingId)) newGroup.value.greetingId = ids[0] ?? '';
});

function charAvatarUrl(avatarPath?: string | null): string | null {
  if (!avatarPath) return null;
  const base = avatarPath.split(/[/\\]/).pop();
  return base ? `/api/avatars/${encodeURIComponent(base)}` : null;
}

function toggleMember(id: string): void {
  if (form.value.memberIds.includes(id)) {
    form.value.memberIds = form.value.memberIds.filter((x) => x !== id);
    form.value.mutedIds = form.value.mutedIds.filter((x) => x !== id);
  } else {
    form.value.memberIds = [...form.value.memberIds, id];
  }
}

function toggleMuted(id: string): void {
  if (form.value.mutedIds.includes(id)) {
    form.value.mutedIds = form.value.mutedIds.filter((x) => x !== id);
  } else {
    form.value.mutedIds = [...form.value.mutedIds, id];
  }
}

async function refresh(): Promise<void> {
  if (!active) return;
  const seq = ++request;
  const revision = chatRevision.value;
  const sid = currentSessionId.value;
  loading.value = true;
  loadFailed.value = false;
  try {
    const [list, cur] = await Promise.all([
      listGroupChats(),
      sid ? getSessionGroupChat(sid) : Promise.resolve({ group: null, members: [] }),
    ]);
    if (seq !== request || !sameSelection(revision) || currentSessionId.value !== sid) return;
    if (cur.group && cur.group.session_id !== sid) throw new Error('返回的群聊不属于当前会话');
    groups.value = list;
    currentGroup.value = cur.group;
    if (cur.group) {
      activeTab.value = 'edit';
      editGroup.value = groupDraft(cur.group);
      keepCharacterId.value =
        cur.group.member_ids.find((id) => !cur.group?.muted_ids.includes(id)) ??
        cur.group.member_ids[0] ?? '';
      convertOpen.value = false;
    } else {
      activeTab.value = list.length ? 'list' : 'create';
    }
  } catch (e: unknown) {
    if (seq !== request || !sameSelection(revision)) return;
    loadFailed.value = true;
    showToast(`加载群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    if (seq === request) loading.value = false;
  }
}

async function enterGroup(characterId: string, sessionId: string): Promise<boolean> {
  if (store.generating || !characterId || !sessionId) return false;
  await store.selectCharacter(characterId, { sessionId });
  if (!active || currentCharacterId.value !== characterId || currentSessionId.value !== sessionId || store.chatUnavailable) return false;
  window.dispatchEvent(new CustomEvent('kedai:group-chat-updated', { detail: { sessionId } }));
  return true;
}

async function onCreateGroup(): Promise<void> {
  if (blocked.value || activeTab.value !== 'create' || requirement.value) return;
  const revision = chatRevision.value;
  busy.value = true;
  try {
    const pickedGreetingChar =
      form.value.greetingSource === 'member'
        ? form.value.greetingId || form.value.memberIds[0]
        : undefined;
    const res = await createGroupChat({
      name: form.value.name.trim(),
      member_ids: form.value.memberIds,
      strategy: form.value.strategy,
      generation_mode: form.value.mode,
      muted_ids: form.value.mutedIds,
      stage_prompt: form.value.stage,
      merge_worldbooks: form.value.mergeBooks,
      greeting: form.value.greetingSource === 'custom' ? form.value.greeting || undefined : undefined,
      greeting_character_id: pickedGreetingChar,
    });
    if (!sameSelection(revision)) return;
    if (!await enterGroup(res.session.character_id, res.session.id)) {
      if (active) {
        activeTab.value = 'list';
        showToast('群聊已创建，未能打开。请重试加载会话，勿重复创建。', 'error');
        await refresh();
      }
      return;
    }
    showToast(`已创建群聊「${res.group.name}」`, 'success');
    store.cancelSettingsReturn();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    close();
  } catch (e: unknown) {
    showToast(`创建群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onSaveCurrentGroup(): Promise<void> {
  const sid = currentSessionId.value;
  const revision = chatRevision.value;
  if (!sid || blocked.value || currentGroup.value?.session_id !== sid) return;
  if (!editing.value || requirement.value) return;
  busy.value = true;
  try {
    await updateGroupChat(sid, {
      name: form.value.name.trim() || '多角色群聊',
      next_speaker_id: speaking.value.find(id => id === currentGroup.value?.next_speaker_id) ?? null,
      member_ids: form.value.memberIds,
      strategy: form.value.strategy,
      generation_mode: form.value.mode,
      muted_ids: form.value.mutedIds,
      stage_prompt: form.value.stage,
      merge_worldbooks: form.value.mergeBooks,
    });
    if (!sameSelection(revision) || sid !== currentSessionId.value) return;
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: sid } }),
    );
    showToast('群聊成员与策略已更新', 'success');
    await refresh();
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

function openConvertToSingle(): void {
  if (!currentGroup.value) return;
  if (!savedMembers.value.some(c => c.id === keepCharacterId.value)) {
    keepCharacterId.value = savedMembers.value[0]?.id ?? '';
  }
  convertOpen.value = !convertOpen.value;
}

async function onDissolveCurrentGroup(): Promise<void> {
  const sid = currentSessionId.value;
  const ownerId = currentCharacterId.value;
  const revision = chatRevision.value;
  if (blocked.value || !sid || !ownerId || currentGroup.value?.session_id !== sid) return;
  const targetCharId = keepCharacterId.value;
  if (!savedMembers.value.some(c => c.id === targetCharId)) return;
  busy.value = true;
  try {
    const res = await deleteGroupChat(sid, targetCharId);
    if (res.character_id && !drafts.reassignChatDraft(sid, ownerId, res.character_id)) {
      showToast('目标角色已有这份存档的草稿，已保留原角色的草稿。', 'info');
    }
    if (!sameSelection(revision) || sid !== currentSessionId.value) return;
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: sid } }),
    );
    convertOpen.value = false;
    currentGroup.value = null;
    if (res.character_id && res.character_id !== currentCharacterId.value &&
        !await enterGroup(res.character_id, sid)) {
      showToast('会话已转移，请重试加载保留角色的存档。', 'error');
      return;
    }
    if (!res.removed || (targetCharId && targetCharId !== res.character_id)) {
      showToast('未能完整转换到所选角色，请刷新查看会话归属。', 'error');
      await refresh();
      return;
    }
    const keptName = characters.value.find((c) => c.id === (res.character_id ?? targetCharId))?.chara_name;
    showToast(
      keptName
        ? `已转为「${keptName}」单人会话（历史记录完整保留）`
        : '已转为单人会话（历史记录完整保留）',
      'success',
    );
    activeTab.value = 'create';
    await refresh();
  } catch (e: unknown) {
    showToast(`操作失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onOpenGroup(g: GroupChatListItem): Promise<void> {
  if (busy.value || loading.value || store.generating) return;
  busy.value = true;
  try {
    if (!await enterGroup(g.character_id, g.session_id)) return;
    store.cancelSettingsReturn();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    close();
  } catch (e: unknown) {
    showToast(`切换群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

async function onDeleteGroupItem(g: GroupChatListItem): Promise<void> {
  if (blocked.value) return;
  const revision = chatRevision.value;
  const ok = await askConfirm({
    title: '删除群聊',
    message: `确定删除群聊「${g.name}」？该群聊会话与聊天记录将一并删除。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok || blocked.value || !sameSelection(revision)) return;
  busy.value = true;
  try {
    const wasActive = currentSessionId.value === g.session_id;
    const result = await deleteGroupChat(g.session_id, undefined, true);
    if (result.session_deleted) drafts.removeChatDrafts({ sessionId: g.session_id });
    if (!sameSelection(revision)) return;
    if (!result.session_deleted) {
      showToast('聊天记录未确认删除，已保留这份会话的草稿。请刷新查看。', 'error');
      await refresh();
      return;
    }
    groups.value = groups.value.filter((x) => x.session_id !== g.session_id);
    if (wasActive) {
      currentGroup.value = null;
      const fallbackCharId = currentCharacterId.value || g.character_id || characters.value[0]?.id;
      if (fallbackCharId) {
        await store.selectCharacter(fallbackCharId);
      }
    } else if (g.character_id === currentCharacterId.value) {
      await store.loadSessions(g.character_id);
    }
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: g.session_id } }),
    );
    showToast(`已删除群聊「${g.name}」`, 'success');
  } catch (e: unknown) {
    showToast(`删除群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busy.value = false;
  }
}

watch([currentSessionId, chatRevision], () => {
  currentGroup.value = null;
  convertOpen.value = false;
  newGroup.value = groupDraft();
  newGroup.value.memberIds = currentCharacterId.value
    ? [currentCharacterId.value]
    : characters.value.slice(0, 2).map(c => c.id);
  void refresh();
}, { immediate: true });
onBeforeUnmount(() => { active = false; ++request; });
</script>
<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal kd-gc-modal" role="dialog" aria-modal="true" aria-label="多角色群聊">
      <ToolWindowHead title="多角色群聊" icon="users-round" @close="close">
        <nav class="kd-gc-tabs" aria-label="群聊">
          <button
            v-for="tab in tabs" :key="tab.id" type="button" class="kd-gc-tab"
            :aria-pressed="activeTab === tab.id" :disabled="busy || loading"
            @click="activeTab = tab.id"
          >{{ tab.title }}</button>
        </nav>
      </ToolWindowHead>

      <div :key="activeTab" class="sv-modal-body kd-gc-body">
        <div v-if="loadFailed" class="gc-empty" role="alert">
          群聊资料加载失败。
          <button type="button" class="sv-btn ghost" @click="refresh">重试加载群聊</button>
        </div>
        <p v-else-if="loading" class="gc-empty" role="status">加载群聊中…</p>

        <section v-else-if="activeTab === 'list'" aria-label="我的群聊">
          <div v-if="!groups.length" class="gc-empty">
            <Icon name="users-round" :size="36" />
            <strong>还没有群聊</strong>
            <button type="button" class="sv-btn primary" @click="activeTab = 'create'">选择角色开始群聊</button>
          </div>
          <template v-else>
            <div class="gc-heading">
              <h3>继续聊天</h3>
              <input v-model="groupQuery" type="search" class="sv-input gc-search" aria-label="搜索群聊" placeholder="搜索群名或成员" />
            </div>
            <p v-if="!visibleGroups.length" class="gc-empty">没有匹配的群聊</p>
            <div v-for="g in visibleGroups" :key="g.session_id" class="gc-list-row">
              <button type="button" class="kd-gc-row" :disabled="busy || store.generating" @click="onOpenGroup(g)">
                <span class="gc-portraits" aria-hidden="true">
                  <span v-for="m in g.members.slice(0, 3)" :key="m.id" class="gc-avatar">
                    <img v-if="charAvatarUrl(m.avatar_file)" :src="charAvatarUrl(m.avatar_file)!" alt="" loading="lazy" />
                    <template v-else>{{ (m.chara_name || m.name).charAt(0) }}</template>
                  </span>
                  <Icon v-if="!g.members.length" name="users-round" />
                </span>
                <span class="gc-group-label">
                  <strong>{{ g.name }}<em v-if="g.session_id === currentSessionId">当前</em></strong>
                  <span>{{ g.members.map(m => m.chara_name || m.name).join('、') }}</span>
                </span>
                <span class="gc-enter">进入</span>
                <Icon name="chevron-right" :size="17" />
              </button>
              <button
                type="button" class="kd-gc-del-btn" :disabled="blocked"
                :aria-label="`删除群聊「${g.name}」`" :title="`删除群聊「${g.name}」`"
                @click="onDeleteGroupItem(g)"
              ><Icon name="trash-2" :size="17" /></button>
            </div>
          </template>
        </section>

        <div v-else class="gc-editor">
          <section aria-label="群成员">
            <div class="gc-heading">
              <h3>群成员 <span>{{ form.memberIds.length }}</span></h3>
              <button type="button" class="gc-link" :disabled="busy || !characters.length" @click="extractModalOpen = true">
                从多人卡提取角色
              </button>
            </div>
            <div v-if="missingIds.length" class="gc-note" role="status">
              找不到 {{ missingIds.length }} 张成员卡。可以先恢复卡片，或从群里移除后再保存。
              <button type="button" class="gc-link" aria-label="移除缺失的成员卡" :disabled="busy" @click="removeMissingMembers">移除缺失成员</button>
            </div>
            <div v-if="characters.length" class="gc-selector">
              <input v-model="memberQuery" type="search" class="sv-input" aria-label="搜索角色" placeholder="搜索角色" />
              <div v-for="c in available.slice(0, shownCount)" :key="c.id" class="gc-character" :class="{ picked: selection.has(c.id) }">
                <button
                  type="button" class="kd-gc-char" :aria-pressed="selection.has(c.id)"
                  :aria-label="(selection.has(c.id) ? '移除' : '加入') + (c.chara_name || c.name)"
                  :disabled="busy" @click="toggleMember(c.id)"
                >
                  <span class="gc-avatar">
                    <img v-if="charAvatarUrl(c.avatar_path)" :src="charAvatarUrl(c.avatar_path)!" alt="" loading="lazy" />
                    <template v-else>{{ (c.chara_name || c.name).charAt(0) }}</template>
                  </span>
                  <span class="gc-name">
                    <strong>{{ c.chara_name || c.name }}</strong>
                    <small v-if="c.name && c.chara_name && c.name !== c.chara_name">{{ c.name }}</small>
                  </span>
                  <Icon :name="selection.has(c.id) ? 'check' : 'plus'" :size="17" />
                </button>
                <button
                  v-if="selection.has(c.id)" type="button" class="kd-gc-mute-btn"
                  :disabled="busy" :aria-pressed="form.mutedIds.includes(c.id)"
                  :aria-label="`${c.chara_name || c.name}仅作背景`"
                  :title="form.mutedIds.includes(c.id) ? '点击允许发言' : '点击改为仅作背景，不参与发言'"
                  @click="toggleMuted(c.id)"
                >{{ form.mutedIds.includes(c.id) ? '仅背景' : '可发言' }}</button>
              </div>
              <p v-if="!available.length" class="gc-note">没有匹配的角色，试试其他名字。</p>
              <button v-if="available.length > shownCount" type="button" class="gc-link" @click="resultLimit = shownCount + 12">显示更多角色</button>
            </div>
            <p v-if="characters.length < 2" class="gc-note">角色库至少要有两位角色，请先添加角色卡。</p>
            <p v-else class="gc-note">点角色名加入或移除，点「可发言」可将角色设为仅背景。</p>
          </section>

          <section class="gc-settings" aria-label="群聊设置">
            <label class="gc-field">
              <span>群聊名称</span>
              <input
                v-model="form.name" type="text" aria-label="群聊名称" class="sv-input"
                :placeholder="editing ? '多角色群聊' : '留空时按成员名命名'" :disabled="busy" />
            </label>
            <label class="gc-field">
              <span>谁来接话</span>
              <select v-model="form.strategy" class="sv-select" aria-label="发言方式" :disabled="busy">
                <option v-for="([label], id) in strategies" :key="id" :value="id">{{ label }}</option>
              </select>
              <small>{{ strategies[form.strategy][1] }}</small>
            </label>
            <details class="gc-more">
              <summary>{{ editing ? '共同场景' : '开场白与共同场景' }}<Icon name="chevron-down" :size="17" /></summary>
              <template v-if="!editing">
                <label class="gc-field">
                  <span>开场白来源</span>
                  <select v-model="form.greetingSource" class="sv-select" aria-label="开场白来源" :disabled="busy">
                    <option value="auto">自动介绍群成员</option>
                    <option value="member">使用某位角色的开场白</option>
                    <option value="custom">自己写开场白</option>
                  </select>
                </label>
                <label v-if="form.greetingSource === 'member'" class="gc-field">
                  <span>开场角色</span>
                  <select v-model="form.greetingId" class="sv-select" :disabled="busy || !selectedCharacters.length">
                    <option v-if="!selectedCharacters.length" value="">先选择群成员</option>
                    <option v-for="c in selectedCharacters" :key="c.id" :value="c.id">{{ c.chara_name || c.name }}</option>
                  </select>
                </label>
                <textarea
                  v-if="form.greetingSource === 'custom'" v-model="form.greeting" class="sv-textarea"
                  aria-label="开场白" rows="3" placeholder="写下群聊的第一条消息" :disabled="busy" />
              </template>
              <label class="gc-field">
                <span>场景描述</span>
                <textarea
                  :id="editing ? 'kd-gc-stage-edit' : 'kd-gc-stage-create'" v-model="form.stage" rows="3"
                  class="sv-textarea" placeholder="可选，例如大家在雨夜的书店相遇" :disabled="busy" />
              </label>
            </details>
            <details class="gc-more">
              <summary>角色设定与世界书<Icon name="chevron-down" :size="17" /></summary>
              <label class="gc-field">
                <span>每轮使用哪些角色卡</span>
                <select v-model="form.mode" class="sv-select" :disabled="busy">
                  <option v-for="([label], id) in modes" :key="id" :value="id">{{ label }}</option>
                </select>
                <small>{{ modes[form.mode][1] }}</small>
              </label>
              <label class="kd-gc-wb-toggle">
                <input v-model="form.mergeBooks" type="checkbox" :disabled="busy" />
                合并成员世界书
              </label>
            </details>
            <template v-if="editing && currentGroup">
              <button type="button" class="gc-link" :disabled="blocked" :aria-expanded="convertOpen" @click="openConvertToSingle">
                {{ convertOpen ? '取消转换' : '转为单人聊' }}
              </button>
              <div v-if="convertOpen" class="kd-gc-convert-box">
                <p class="gc-note">选一位已保存的群成员接收全部聊天记录。转换后会结束群聊。</p>
                <select v-model="keepCharacterId" class="sv-select" aria-label="保留角色" :disabled="busy">
                  <option v-for="c in savedMembers" :key="c.id" :value="c.id">{{ c.chara_name || c.name }}</option>
                </select>
                <button type="button" class="sv-btn primary" :disabled="blocked || !savedMembers.some(c => c.id === keepCharacterId)" @click="onDissolveCurrentGroup">
                  确认转为单人聊
                </button>
              </div>
            </template>
          </section>
        </div>
      </div>

      <footer v-if="activeTab !== 'list' && !loading && !loadFailed" class="sv-modal-foot gc-foot">
        <span aria-live="polite">{{ requirement || `已选 ${form.memberIds.length} 位，${speaking.length} 位可发言` }}</span>
        <button
          type="button" class="sv-btn primary sv-btn-fill" :disabled="blocked || !!requirement"
          @click="editing ? onSaveCurrentGroup() : onCreateGroup()"
        >{{ busy ? '处理中…' : editing ? '保存群设置' : '开始群聊' }}</button>
      </footer>
    </div>
    <CharacterExtractModal
      v-if="extractModalOpen"
      :character="null"
      @close="extractModalOpen = false"
      @extracted="onExtractedCharacter"
    />
  </div>
</template>

<style scoped>
.kd-gc-modal {
  width: min(920px, 94vw);
  height: min(82dvh, 688px);
  container: group-editor / inline-size;
}
.kd-gc-body {
  min-height: 0;
  font-size: 15px;
  line-height: 1.55;
  color: var(--sv-ink);
}
.kd-gc-modal :is(button, summary) { cursor: pointer; touch-action: manipulation }
.kd-gc-modal button:disabled { opacity: .55; cursor: default }
.kd-gc-modal :is(button, summary):focus-visible { outline: var(--focus-ring); outline-offset: 1px }
.kd-gc-body .icon {
  fill: none;
  flex: none;
  stroke: currentColor;
  stroke-width: var(--scene-pen, 1.75);
  stroke-linecap: round;
  stroke-linejoin: round;
}
.kd-gc-modal :where(button:not(.sv-btn)) {
  font: inherit;
  color: inherit;
  background: none;
  border: none;
}
.kd-gc-tabs {
  display: flex;
  align-items: stretch;
  gap: 2px;
  padding: 3px;
  background: var(--sv-surface);
  border-radius: 13px;
  font-size: 14px;
  color: var(--sv-ink-dim);
}
.kd-gc-tabs .kd-gc-tab {
  min-height: 38px;
  padding: 5px 14px;
  border-radius: 10px;
}
.kd-gc-tabs .kd-gc-tab[aria-pressed=true] {
  background: var(--sv-surface-elevated);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.gc-editor {
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  gap: 26px;
}
.gc-settings {
  min-width: 0;
  border-inline-start: 1px solid var(--sv-line);
  padding-inline-start: 26px;
}
.gc-heading, .gc-list-row, .kd-gc-row, .gc-character, .kd-gc-char, .kd-gc-wb-toggle, .gc-more summary {
  display: flex;
  align-items: center;
  gap: 10px;
}
.gc-heading { justify-content: space-between; margin-bottom: 10px; flex-wrap: wrap; min-height: 36px }
.gc-heading h3 { margin: 0; font: 700 17px/1.4 var(--scene-book, serif) }
.gc-heading h3 span { margin-left: 4px; font-size: 14px; color: var(--sv-pink-deep) }
.kd-gc-body :is(.sv-input, .sv-select, .sv-textarea) {
  font: inherit;
  flex: none;
  width: 100%;
  min-width: 0;
  max-width: 100%;
  min-height: 42px;
  padding-block: 8px;
  border: 1px solid var(--sv-line);
  border-radius: 11px;
  background-color: var(--sv-surface-elevated);
  color: var(--sv-ink);
}
.kd-gc-body .sv-textarea { display: block; resize: vertical; padding-inline: 12px }
.kd-gc-body .gc-search { width: min(250px, 100%); flex: 0 1 250px }
.kd-gc-body .gc-link {
  padding: 6px 0;
  min-height: 36px;
  font-size: 13px;
  color: var(--sv-pink-deep);
}
.gc-link:enabled:hover { text-decoration: underline; text-underline-offset: 3px }
.gc-character {
  padding-inline: 8px;
  margin-top: 5px;
  border-radius: 12px;
}
.gc-character.picked { background: var(--sv-pink-light) }
.kd-gc-char, .kd-gc-row {
  flex: 1;
  min-width: 0;
  padding: 8px 0;
  text-align: start;
}
.gc-character:has(.kd-gc-char:enabled:hover), .kd-gc-row:enabled:hover {
  background: color-mix(in srgb, var(--sv-pink-deep) 9%, transparent);
}
.gc-avatar {
  flex: none;
  width: 38px;
  height: 38px;
  display: grid;
  place-items: center;
  overflow: hidden;
  border-radius: 50%;
  background: var(--sv-surface-elevated);
  color: var(--sv-pink-deep);
  font: 700 16px/1 var(--scene-book, serif);
}
.gc-avatar img { width: 100%; height: 100%; object-fit: cover }
.gc-name, .gc-group-label { display: grid; flex: 1; min-width: 0; text-align: start }
.gc-name :is(strong,small), .gc-group-label > * { overflow: hidden; white-space: nowrap; text-overflow: ellipsis }
.gc-name small, .gc-group-label > span, .gc-note, .gc-field small, .gc-foot span {
  color: var(--sv-ink-dim);
  font-size: 13px;
  font-weight: 400;
}
.gc-group-label em { padding-left: 8px; color: var(--sv-pink-deep); font-size: 13px; font-weight: 500; font-style: normal }
.gc-note { margin: 12px 0 0 }
.kd-gc-char .icon, .gc-enter { color: var(--sv-pink-deep) }
.kd-gc-body .kd-gc-mute-btn {
  flex: none;
  border-radius: 9px;
  background: var(--sv-surface-elevated);
  color: var(--sv-pink-deep);
  min-height: 36px;
  padding: 5px 12px;
  font-size: 13px;
}
.kd-gc-body .kd-gc-mute-btn[aria-pressed=true] { color: var(--sv-ink-dim); background: transparent; box-shadow: inset 0 0 0 1px var(--sv-line-strong) }
.gc-field { display: grid; gap: 7px; margin: 0 0 18px }
.gc-field > span { font-weight: 600 }
.gc-more { border-top: 1px solid var(--sv-line) }
.gc-more summary { justify-content: space-between; padding-block: 14px; list-style: none; font-weight: 600 }
.gc-more summary::-webkit-details-marker { display: none }
.gc-more[open] summary .icon { transform: rotate(180deg) }
.gc-more > textarea { margin-bottom: 18px }
.kd-gc-wb-toggle { margin-bottom: 14px; cursor: pointer }
.kd-gc-wb-toggle input { width: 18px; height: 18px; accent-color: var(--sv-pink-deep) }
.kd-gc-convert-box { display: grid; gap: 10px; justify-items: start }
.gc-foot { justify-content: space-between; align-items: center; gap: 10px }
.gc-foot .sv-btn-fill { flex: none; min-height: 42px; min-width: 125px; font-size: 15px }
.gc-foot span { flex: 1; min-width: 100px }
.gc-empty { display: grid; gap: 18px; justify-items: center; margin: 12% auto; color: var(--sv-ink-dim) }
.gc-list-row { padding: 6px 0; border-bottom: 1px solid var(--sv-line) }
.kd-gc-row { padding: 10px 12px; border-radius: 12px }
.gc-portraits { display: flex; align-items: center; width: 82px }
.gc-portraits .gc-avatar + .gc-avatar { margin-inline-start: -18px; box-shadow: 0 0 0 2px var(--sv-surface) }
.kd-gc-body .kd-gc-del-btn {
  display: grid;
  place-items: center;
  width: 42px;
  height: 42px;
  border-radius: 12px;
  color: var(--sv-ink-dim);
}
.kd-gc-body .kd-gc-del-btn:enabled:hover { color: var(--sv-red); background: color-mix(in srgb, var(--sv-red) 8%, transparent) }
@container group-editor (max-width: 680px) {
  .gc-editor { grid-template-columns: minmax(0, 1fr); gap: 20px }
  .gc-settings { border-inline-start: none; border-top: 1px solid var(--sv-line); padding: 18px 0 0 }
  .kd-gc-tabs { font-size: 14px }
  .kd-gc-tabs .kd-gc-tab { padding-inline: 6px }
  .kd-gc-body :is(.sv-input,.sv-select,.sv-textarea) { font-size: 16px }
  .gc-list-row { gap: 2px }
  .kd-gc-row { padding-inline: 3px }
  .gc-portraits { width: 58px }
  .gc-portraits .gc-avatar:nth-child(3), .gc-enter { display: none }
  .gc-foot .sv-btn-fill { min-width: 108px; padding-inline: 12px }
  .kd-gc-body .gc-search { flex: 1 1 180px }
}
</style>
