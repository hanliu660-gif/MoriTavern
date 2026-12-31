<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 剧情分支树视图弹窗（Phase 3.3）：
// 紧凑树状图展示当前角色的全部会话分支，支持星标结局、标签备注、重命名、一键跳转与干净阅读导出。
import { openReaderTarget } from './reader/readerTarget';
import { onUnmounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useSessionDeletion } from '../composables/useSessionDeletion';
import { useAppStore } from '../store';
import {
  fetchCleanChatExport,
  getSessionBranchTree,
  updateSessionBranchMeta,
  type BranchTreeNode,
} from '../api/phase3';
import { useDialogFocus } from '../composables/useDialogFocus';
import { askPrompt, showToast } from '../composables/useFeedback';
import { reportExportSuccess } from '../composables/useExportFeedback';
import { sanitizeExportFileName, saveHtmlFile, saveMarkdownFile } from '../exportFile';

const store = useAppStore();
const { deleting, confirmDelete } = useSessionDeletion();
const { currentCharacterId, currentCharacterName, currentSessionId } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const loading = ref(false);
const exportingId = ref<string | null>(null);
const nodes = ref<BranchTreeNode[]>([]);

function close(): void {
  store.closeBranchTree();
}
useDialogFocus(modalMask, close);

function formatChars(n: number): string {
  if (n >= 10000) return `${(n / 10000).toFixed(1)}万字`;
  return `${n}字`;
}

let treeRequest = 0;
async function loadTree(): Promise<void> {
  const request = ++treeRequest;
  const cid = currentCharacterId.value;
  if (!cid) {
    nodes.value = [];
    loading.value = false;
    return;
  }
  loading.value = true;
  try {
    const tree = await getSessionBranchTree(cid);
    if (request !== treeRequest || currentCharacterId.value !== cid) return;
    if (tree.some(row => row.character_id && row.character_id !== cid)) throw new Error('所选角色与分支不一致');
    nodes.value = tree;
  } catch (e: unknown) {
    if (request !== treeRequest || currentCharacterId.value !== cid) return;
    showToast(`加载剧情分支树失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    if (request === treeRequest) loading.value = false;
  }
}

async function jumpTo(node: BranchTreeNode): Promise<void> {
  if (node.character_id !== currentCharacterId.value) return;
  if (await openReaderTarget(store, node.id)) close();
}

async function toggleStar(node: BranchTreeNode): Promise<void> {
  try {
    const next = !node.starred;
    await updateSessionBranchMeta(node.id, { starred: next });
    node.starred = next;
    showToast(next ? '已星标收藏该结局分支' : '已取消星标', 'success');
  } catch (e: unknown) {
    showToast(`更新星标失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function editLabel(node: BranchTreeNode): Promise<void> {
  const val = await askPrompt({
    title: '分支标记 / 结局备注',
    defaultValue: node.branch_label,
    placeholder: '例：真结局、雨夜线、IF 线',
    confirmText: '保存',
  });
  if (val === null) return;
  try {
    const meta = await updateSessionBranchMeta(node.id, { branch_label: val });
    node.branch_label = meta.branch_label;
    showToast('分支标签已更新', 'success');
  } catch (e: unknown) {
    showToast(`更新失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function renameNode(node: BranchTreeNode): Promise<void> {
  const next = await askPrompt({
    title: '重命名分支会话',
    defaultValue: node.title,
    placeholder: '输入新的会话标题',
    confirmText: '保存',
  });
  if (next === null || !next.trim()) return;
  try {
    if (!await store.renameSession(node.id, next.trim())) return;
    node.title = next.trim();
    showToast('已重命名', 'success');
  } catch (e: unknown) {
    showToast(`重命名失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function exportClean(node: BranchTreeNode, format: 'md' | 'html'): Promise<void> {
  exportingId.value = `${node.id}:${format}`;
  try {
    const text = await fetchCleanChatExport(node.id, format);
    const fileName = `${sanitizeExportFileName(node.title || 'story', 'story')}-干净阅读版.${format}`;
    const res = format === 'html' ? await saveHtmlFile(fileName, text) : await saveMarkdownFile(fileName, text);
    if (!res.saved) return;
    reportExportSuccess(res, `已导出干净阅读版（.${format}）`);
  } catch (e: unknown) {
    showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    exportingId.value = null;
  }
}

async function deleteBranch(node: BranchTreeNode): Promise<void> {
  if (nodes.value.length <= 1) return;
  await confirmDelete(node.id, {
    title: '删除分支会话',
    message: `确定删除分支「${node.title}」（共 ${node.message_count} 条消息）吗？删除后无法恢复。`,
    confirmText: '删除',
  }, '已删除分支', loadTree);
}

watch(currentCharacterId, () => {
  nodes.value = [];
  void loadTree();
}, { immediate: true, flush: 'sync' });
onUnmounted(() => { ++treeRequest; });
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal kd-bt-modal" role="dialog" aria-modal="true" aria-label="剧情分支树">
      <ToolWindowHead :title="`剧情分支树 · ${currentCharacterName || '未选角色'}`" icon="git-branch" @close="close" />
      <div class="sv-modal-body kd-bt-body">
        <p class="kd-bt-tip">
          展示当前角色卡的全部主线与分叉分支（在任意消息操作栏点「⋯ → 从此分支」即可创建新分支）；导出自动剔除思维链与变量标签。
        </p>
        <div v-if="loading" class="kd-bt-empty">正在读取分支谱系…</div>
        <div v-else-if="nodes.length === 0" class="kd-bt-empty">当前角色暂无会话分支。</div>
        <div v-else class="kd-bt-list">
          <div
            v-for="node in nodes"
            :key="node.id"
            class="kd-bt-row"
            :class="{ current: node.id === currentSessionId, starred: node.starred }"
            :style="{ marginLeft: `${Math.min(node.depth, 5) * 18}px` }"
          >
            <div class="kd-bt-main" @click="jumpTo(node)">
              <div class="kd-bt-title-line">
                <span v-if="node.depth > 0" class="kd-bt-connector" aria-hidden="true">└</span>
                <strong class="kd-bt-title">{{ node.title }}</strong>
                <span v-if="node.id === currentSessionId" class="kd-bt-pill current">当前</span>
                <span v-if="node.branch_label" class="kd-bt-pill label">{{ node.branch_label }}</span>
              </div>
              <div class="kd-bt-meta">
                <span>{{ node.message_count }} 条消息</span>
                <span>{{ formatChars(node.char_count) }}</span>
                <span v-if="node.fork_from_message_id">
                  分叉自 #{{ node.fork_from_message_id }}{{ node.fork_excerpt ? `：「${node.fork_excerpt}…」` : '' }}
                </span>
              </div>
            </div>
            <div class="kd-bt-ops">
              <button
                type="button"
                class="kd-bt-btn"
                :class="{ active: node.starred }"
                :title="node.starred ? '取消星标收藏' : '星标收藏结局'"
                @click="toggleStar(node)"
              >{{ node.starred ? '★' : '☆' }}</button>
              <button type="button" class="kd-bt-btn" @click="editLabel(node)">标签</button>
              <button type="button" class="kd-bt-btn" @click="renameNode(node)">改名</button>
              <button
                type="button"
                class="kd-bt-btn"
                :disabled="exportingId === `${node.id}:md`"
                @click="exportClean(node, 'md')"
              >MD</button>
              <button
                type="button"
                class="kd-bt-btn"
                :disabled="exportingId === `${node.id}:html`"
                @click="exportClean(node, 'html')"
              >HTML</button>
              <button
                v-if="nodes.length > 1"
                type="button"
                class="kd-bt-btn kd-bt-del"
                title="删除该废弃分支"
                :disabled="deleting"
                @click="deleteBranch(node)"
              >删</button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-bt-modal {
  width: min(760px, calc(100vw - 40px));
  max-height: min(86vh, 720px);
}
@media (max-width: 767px) {
  .kd-bt-modal {
    width: 100%;
    max-height: none;
  }
}
.kd-bt-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-bt-tip {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-bt-empty {
  padding: var(--space-6);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-bt-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-bt-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-bt-row.current {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-bt-main {
  flex: 1 1 220px;
  min-width: 0;
  cursor: pointer;
}
.kd-bt-title-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-bt-connector {
  color: var(--sv-ink-faint);
  font-family: var(--font-mono);
}
.kd-bt-title {
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-bt-pill {
  padding: 0 var(--space-1-5);
  border-radius: 999px;
  font-size: var(--text-2xs);
  font-weight: 600;
}
.kd-bt-pill.current {
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-bt-pill.label {
  background: var(--sv-surface);
  border: var(--bw-thin) solid var(--sv-line-strong);
  color: var(--sv-ink-soft);
}
.kd-bt-meta {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2-5);
  margin-top: var(--space-1);
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-bt-ops {
  display: inline-flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}
.kd-bt-btn {
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-bt-btn.active {
  color: var(--sv-yellow-deep);
  border-color: var(--sv-yellow);
  background: var(--sv-pink-light);
}
.kd-bt-btn.kd-bt-del {
  color: var(--sv-red);
}
</style>
