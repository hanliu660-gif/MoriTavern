<script setup lang="ts">
// Phase 4.1：群聊成员点将条（仅当前会话为群聊时渲染，单人会话零可见、零占位）。
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import {
  getSessionGroupChat,
  setGroupNextSpeaker,
  type GroupChatConfig,
  type GroupMemberView,
} from '../api/phase4';
import { showToast } from '../composables/useFeedback';

const store = useAppStore();
const { currentSessionId, generating } = storeToRefs(store);

const group = ref<GroupChatConfig | null>(null);
const members = ref<GroupMemberView[]>([]);

async function loadGroup(): Promise<void> {
  const sid = currentSessionId.value;
  if (!sid) {
    group.value = null;
    members.value = [];
    return;
  }
  try {
    const res = await getSessionGroupChat(sid);
    group.value = res.group;
    members.value = res.members;
  } catch {
    group.value = null;
    members.value = [];
  }
}

async function onPickNext(member: GroupMemberView): Promise<void> {
  if (!group.value || member.muted) return;
  const nextId = group.value.next_speaker_id === member.id ? null : member.id;
  try {
    const res = await setGroupNextSpeaker(group.value.session_id, nextId);
    group.value = res.group;
    members.value = res.members;
    showToast(
      nextId ? `已点将「${member.chara_name}」下一位发言` : '已恢复自动挑选下一位发言人',
      'info',
    );
  } catch (e: unknown) {
    showToast(`点将失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onTriggerReply(): Promise<void> {
  if (!group.value || generating.value) return;
  await store.triggerGroupReply();
  await loadGroup();
}

function onGroupUpdated(ev: Event): void {
  const detail = (ev as CustomEvent<{ sessionId?: string }>).detail;
  if (!detail?.sessionId || detail.sessionId === currentSessionId.value) {
    void loadGroup();
  }
}

watch(currentSessionId, () => {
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
  window.removeEventListener('kedai:group-chat-updated', onGroupUpdated);
});
</script>

<template>
  <div v-if="group" class="kd-gbar" role="region" aria-label="群聊成员点将条">
    <span class="kd-gbar-tag">群聊 · {{ members.length }}人</span>
    <div class="kd-gbar-members">
      <button
        v-for="m in members"
        :key="m.id"
        type="button"
        class="kd-gbar-pill"
        :class="{
          active: group.next_speaker_id === m.id,
          last: !group.next_speaker_id && group.last_speaker_id === m.id,
          muted: m.muted,
        }"
        :disabled="m.muted || generating"
        :title="m.muted ? `${m.chara_name}（暂离）` : `点击点将「${m.chara_name}」下一位发言`"
        @click="onPickNext(m)"
      >
        <span class="kd-gbar-av">
          <img v-if="m.avatar_file" :src="`/api/avatars/${encodeURIComponent(m.avatar_file)}`" alt="" />
          <template v-else>{{ m.chara_name.charAt(0) }}</template>
        </span>
        <span class="kd-gbar-name">{{ m.chara_name }}</span>
      </button>
    </div>
    <button
      type="button"
      class="sv-btn primary sv-btn-sm kd-gbar-act"
      :disabled="generating"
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
.kd-gbar-pill {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: calc(var(--space-1) / 2) var(--space-2) calc(var(--space-1) / 2) calc(var(--space-1) / 2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  white-space: nowrap;
  cursor: pointer;
  flex-shrink: 0;
}
.kd-gbar-pill.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.kd-gbar-pill.muted {
  opacity: 0.45;
  cursor: not-allowed;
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
