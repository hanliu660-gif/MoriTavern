<script setup lang="ts">
// 角色档案中心 · 页签 2「世界书与绑定」：
// 展示角色卡内嵌世界书条目数、已绑定独立世界书（启停/解绑）与其他世界书快速绑定
import { computed, onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { showToast } from '../../composables/useFeedback';
import type { WorldBookRecord } from '../../api';

const props = defineProps<{
  characterId: string;
  embeddedEntryCount: number;
}>();

const emit = defineEmits<{
  (e: 'open-worldbooks'): void;
}>();

const store = useAppStore();
const { worldBooks } = storeToRefs(store);
const busyId = ref<string | null>(null);

const boundBooks = computed<WorldBookRecord[]>(() =>
  worldBooks.value.filter((w) => w.character_id === props.characterId),
);
const otherBooks = computed<WorldBookRecord[]>(() =>
  worldBooks.value.filter((w) => w.character_id !== props.characterId),
);

async function toggleEnabled(book: WorldBookRecord): Promise<void> {
  if (busyId.value) return;
  busyId.value = book.id;
  try {
    await store.updateWorldBook(book.id, { enabled: !book.enabled });
    showToast(`世界书「${book.name}」已${!book.enabled ? '启用' : '停用'}`, 'success');
  } catch (e: unknown) {
    showToast(`更新世界书失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busyId.value = null;
  }
}

async function bindToCharacter(book: WorldBookRecord): Promise<void> {
  if (busyId.value) return;
  busyId.value = book.id;
  try {
    await store.updateWorldBook(book.id, { character_id: props.characterId, enabled: true });
    showToast(`已将「${book.name}」绑定到此角色`, 'success');
  } catch (e: unknown) {
    showToast(`绑定失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busyId.value = null;
  }
}

async function unbindToGlobal(book: WorldBookRecord): Promise<void> {
  if (busyId.value) return;
  busyId.value = book.id;
  try {
    await store.updateWorldBook(book.id, { character_id: '' });
    showToast(`已解除绑定，「${book.name}」转为全局世界书`, 'success');
  } catch (e: unknown) {
    showToast(`解绑失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busyId.value = null;
  }
}

onMounted(() => {
  void store.loadWorldBooks();
});
</script>

<template>
  <div class="kd-wb-tab">
    <section class="kd-wb-card">
      <div class="kd-wb-card-head">
        <div>
          <strong class="kd-wb-title">角色卡内嵌世界书</strong>
          <p class="kd-wb-sub">
            {{ embeddedEntryCount > 0 ? `共 ${embeddedEntryCount} 条随卡内嵌设定条目，会话中自动参与关键词触发。` : '当前角色卡未内嵌世界书条目。' }}
          </p>
        </div>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="emit('open-worldbooks')">
          打开世界书管理
        </button>
      </div>
    </section>

    <section class="kd-wb-sec">
      <div class="kd-wb-sec-title">已绑定到此角色的独立世界书（{{ boundBooks.length }}）</div>
      <div v-if="boundBooks.length === 0" class="kd-wb-empty">
        暂未绑定专属独立世界书，可从下方列表一键绑定。
      </div>
      <div v-else class="kd-wb-list">
        <div v-for="b in boundBooks" :key="b.id" class="kd-wb-row">
          <div class="kd-wb-row-info">
            <strong class="kd-wb-row-name">{{ b.name }}</strong>
            <span class="kd-wb-row-meta">{{ b.entry_count }} 条目 · {{ b.enabled ? '已启用' : '已停用' }}</span>
          </div>
          <div class="kd-wb-row-ops">
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="busyId === b.id"
              @click="toggleEnabled(b)"
            >
              {{ b.enabled ? '停用' : '启用' }}
            </button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="busyId === b.id"
              @click="unbindToGlobal(b)"
            >
              转为全局（其他角色也可用）
            </button>
          </div>
        </div>
      </div>
    </section>

    <section class="kd-wb-sec">
      <div class="kd-wb-sec-title">全局与其他世界书（{{ otherBooks.length }}）</div>
      <div v-if="otherBooks.length === 0" class="kd-wb-empty">
        世界书库暂无其他独立世界书，可点上方「打开世界书管理」导入 JSON。
      </div>
      <div v-else class="kd-wb-list">
        <div v-for="b in otherBooks" :key="b.id" class="kd-wb-row">
          <div class="kd-wb-row-info">
            <strong class="kd-wb-row-name">{{ b.name }}</strong>
            <span class="kd-wb-row-meta">
              {{ b.entry_count }} 条目 · {{ b.character_name ? `当前绑于：${b.character_name}` : '全局生效' }}
            </span>
          </div>
          <div class="kd-wb-row-ops">
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="busyId === b.id"
              @click="bindToCharacter(b)"
            >
              绑定到此角色
            </button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-wb-tab {
  display: flex;
  flex-direction: column;
  gap: var(--space-3-5);
}
.kd-wb-card {
  padding: var(--space-3-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
}
.kd-wb-card-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2-5);
}
.kd-wb-title {
  display: block;
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-wb-sub {
  margin: var(--space-1) 0 0;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
.kd-wb-sec {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-wb-sec-title {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.kd-wb-empty {
  padding: var(--space-4) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-wb-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-wb-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-wb-row-info {
  min-width: 0;
  flex: 1 1 180px;
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.kd-wb-row-name {
  font-size: var(--text-sm);
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kd-wb-row-meta {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-wb-row-ops {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
}
</style>
