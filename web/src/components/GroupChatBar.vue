<script setup lang="ts">
// Phase 4.1：群聊成员点将条（仅当前会话为群聊时渲染，单人会话零可见、零占位）。
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import {
  getSessionGroupChat,
  setGroupNextSpeaker,
  updateGroupChat,
  type GroupChatConfig,
  type GroupMemberView,
} from '../api/phase4';
import { showToast } from '../composables/useFeedback';

const store = useAppStore();
const { currentSessionId, chatRevision, chatUnavailable, generating } = storeToRefs(store);

const group = ref<GroupChatConfig | null>(null);
const members = ref<GroupMemberView[]>([]);
const writing = ref(false);
const blocked = computed(() => writing.value || chatUnavailable.value || generating.value ||
  !group.value || group.value.session_id !== currentSessionId.value);
let request = 0;

async function loadGroup(): Promise<void> {
  const seq = ++request;
  writing.value = false;
  const sid = currentSessionId.value;
  if (!sid) {
    group.value = null;
    members.value = [];
    return;
  }
  try {
    const res = await getSessionGroupChat(sid);
    if (seq !== request || currentSessionId.value !== sid) return;
    if (res.group && res.group.session_id !== sid) throw new Error('群聊会话不一致');
    group.value = res.group;
    members.value = res.members;
  } catch {
    if (seq !== request || currentSessionId.value !== sid) return;
    group.value = null;
    members.value = [];
  }
}

async function onPickNext(member: GroupMemberView): Promise<void> {
  if (!group.value || member.muted || blocked.value) return;
  const seq = ++request;
  writing.value = true;
  const nextId = group.value.next_speaker_id === member.id ? null : member.id;
  try {
    const res = await setGroupNextSpeaker(group.value.session_id, nextId);
    if (seq !== request || res.group.session_id !== currentSessionId.value) return;
    group.value = res.group;
    members.value = res.members;
    showToast(
      nextId
        ? group.value.strategy === 'ensemble'
          ? `已临时聚光「${member.chara_name}」下一轮主演`
          : `已点将「${member.chara_name}」下一位发言`
        : group.value.strategy === 'ensemble'
          ? '已恢复全员同屏自由互动'
          : '已恢复自动挑选下一位发言人',
      'info',
    );
  } catch (e: unknown) {
    if (seq !== request) return;
    showToast(`点将失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    if (seq === request) writing.value = false;
  }
}

async function onToggleMute(member: GroupMemberView): Promise<void> {
  if (!group.value || blocked.value) return;
  const seq = ++request;
  writing.value = true;
  const mutedSet = new Set(group.value.muted_ids);
  if (mutedSet.has(member.id)) mutedSet.delete(member.id);
  else mutedSet.add(member.id);
  const nextMuted = Array.from(mutedSet);
  const nextSpeaker = group.value.next_speaker_id === member.id && mutedSet.has(member.id)
    ? null
    : group.value.next_speaker_id;
  try {
    const res = await updateGroupChat(group.value.session_id, {
      name: group.value.name,
      member_ids: group.value.member_ids,
      strategy: group.value.strategy,
      generation_mode: group.value.generation_mode ?? 'append_disabled',
      next_speaker_id: nextSpeaker,
      muted_ids: nextMuted,
    });
    if (seq !== request || res.group.session_id !== currentSessionId.value) return;
    group.value = res.group;
    members.value = res.members;
    showToast(
      mutedSet.has(member.id)
        ? `已将「${member.chara_name}」设为仅背景设定（不抢话）`
        : `已恢复「${member.chara_name}」在场发言`,
      'info',
    );
  } catch (e: unknown) {
    if (seq !== request) return;
    showToast(`切换状态失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    if (seq === request) writing.value = false;
  }
}

async function onTriggerReply(): Promise<void> {
  if (blocked.value) return;
  const revision = chatRevision.value;
  await store.triggerGroupReply();
  if (chatRevision.value === revision) await loadGroup();
}

function onGroupUpdated(ev: Event): void {
  const detail = (ev as CustomEvent<{ sessionId?: string }>).detail;
  if (!detail?.sessionId || detail.sessionId === currentSessionId.value) {
    void loadGroup();
  }
}

watch([currentSessionId, chatRevision], () => {
  group.value = null;
  members.value = [];
  writing.value = false;
  void loadGroup();
}, { immediate: true });

watch(generating, (isGen, wasGen) => {
  if (wasGen && !isGen && group.value) {
    void loadGroup();
  }
});

onMounted(() => {
  window.addEventListener('kedai:group-chat-updated', onGroupUpdated);
});
onBeforeUnmount(() => {
  ++request;
  window.removeEventListener('kedai:group-chat-updated', onGroupUpdated);
});
</script>

<template>
  <div v-if="group" class="kd-gbar" role="region" aria-label="群聊成员点将条">
    <span class="kd-gbar-tag">
      {{ group.strategy === 'ensemble' ? `合写 · ${members.length}卡` : `群聊 · ${members.length}人` }}
    </span>
    <div class="kd-gbar-members">
      <div
        v-for="m in members"
        :key="m.id"
        class="kd-gbar-chip"
        :class="{
          active: group.next_speaker_id === m.id,
          last: !group.next_speaker_id && group.last_speaker_id === m.id,
          muted: m.muted,
        }"
      >
        <button
          type="button"
          class="kd-gbar-pill"
          :class="{
            active: group.next_speaker_id === m.id,
            last: !group.next_speaker_id && group.last_speaker_id === m.id,
            muted: m.muted,
          }"
          :disabled="m.muted || blocked"
          :title="m.muted ? `${m.chara_name}（仅背景设定）` : group.strategy === 'ensemble' ? `点击临时聚光「${m.chara_name}」下一轮主演` : `点击点将「${m.chara_name}」下一位发言`"
          @click="onPickNext(m)"
        >
          <span class="kd-gbar-av">
            <img v-if="m.avatar_file" :src="`/api/avatars/${encodeURIComponent(m.avatar_file)}`" alt="" />
            <template v-else>{{ m.chara_name.charAt(0) }}</template>
          </span>
          <span class="kd-gbar-name">{{ m.chara_name }}</span>
        </button>
        <button
          type="button"
          class="kd-gbar-role"
          :class="{ muted: m.muted }"
          :disabled="blocked"
          :title="m.muted ? '当前仅作背景设定，点击恢复在场发言' : '点击切换为仅背景设定（不抢话）'"
          @click.stop="onToggleMute(m)"
        >{{ m.muted ? '背景' : '在场' }}</button>
      </div>
    </div>
    <button
      type="button"
      class="sv-btn primary sv-btn-sm kd-gbar-act"
      :disabled="blocked"
      title="不发用户消息，直接让指定或下一位群成员接话续演"
      @click="onTriggerReply"
    >▶ 接话</button>
    <button
      type="button"
      class="sv-btn ghost sv-btn-sm kd-gbar-act"
      title="管理群成员与发言策略"
      @click="store.openGroupChat()"
    >管理</button>
  </div>
</template>

<style scoped>
.kd-gbar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-1-5) var(--space-2-5);
  margin-bottom: var(--space-1-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-gbar-tag {
  font-size: var(--text-2xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
  white-space: nowrap;
}
.kd-gbar-members {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.kd-gbar-members::-webkit-scrollbar {
  display: none;
}
.kd-gbar-chip {
  display: inline-flex;
  align-items: center;
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  flex-shrink: 0;
}
.kd-gbar-chip.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-gbar-chip.muted {
  opacity: 0.72;
}
.kd-gbar-pill {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: calc(var(--space-1) / 2) var(--space-1-5) calc(var(--space-1) / 2) calc(var(--space-1) / 2);
  border: 0;
  border-radius: 999px 0 0 999px;
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  white-space: nowrap;
  cursor: pointer;
}
.kd-gbar-pill.active {
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-gbar-pill.muted {
  cursor: not-allowed;
}
.kd-gbar-role {
  padding: calc(var(--space-1) / 2) var(--space-1-5);
  border: 0;
  border-left: var(--bw-thin) solid var(--sv-line);
  border-radius: 0 999px 999px 0;
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-gbar-role:hover {
  color: var(--sv-ink);
}
.kd-gbar-role.muted {
  color: var(--sv-pink-deep);
  font-weight: 600;
}
.kd-gbar-av {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-gbar-av img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-gbar-name {
  max-width: 76px;
  overflow: hidden;
  text-overflow: ellipsis;
}
.kd-gbar-act {
  flex-shrink: 0;
}
</style>
