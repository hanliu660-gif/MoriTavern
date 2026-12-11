<script setup lang="ts">
// 移动端酒馆快捷工具箱底抽屉（2026-12-05）：
// 将手机端高频使用的「世界书 / 作者注 / 提示词与 ST 预设 / 脚本管理 / 快速回复 / 记忆库」
// 一步直达，替代原先在底部导航重复占位的「角色中 ⇄」按钮。
import { onBeforeUnmount, onMounted } from 'vue';
import { useAppStore } from '../store';
import type { ModalFlag } from '../modals';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void; (e: 'before-open'): void }>();

const store = useAppStore();

function openModal(flag: ModalFlag): void {
  emit('close');
  emit('before-open');
  store[flag] = true;
}

function openCharacterHub(): void {
  emit('close');
  emit('before-open');
  store.openCharacterHub(store.currentCharacterId, 'stats');
}

function openAuthorNote(): void {
  emit('close');
  emit('before-open');
  window.dispatchEvent(new Event('kedai:open-author-note'));
}

function openPromptInject(): void {
  emit('close');
  emit('before-open');
  store.openSettingsAt('prompt');
  window.dispatchEvent(new Event('kedai:prefer-st-preset'));
}

function openAgentPanel(): void {
  emit('close');
  window.dispatchEvent(new Event('kedai:nav-agent'));
}

function onKeydown(e: KeyboardEvent): void {
  if (props.open && e.key === 'Escape') {
    e.preventDefault();
    emit('close');
  }
}

onMounted(() => document.addEventListener('keydown', onKeydown));
onBeforeUnmount(() => document.removeEventListener('keydown', onKeydown));
</script>

<template>
  <Transition name="sv-fade">
    <div v-if="props.open" class="sv-tb-mask" @click.self="emit('close')">
      <div class="sv-tb-sheet" role="dialog" aria-modal="true" aria-label="快捷工具箱">
        <div class="sv-tb-head">
          <span class="sv-tb-title">酒馆快捷工具箱</span>
          <button type="button" class="sv-icon-btn" aria-label="关闭工具箱" @click="emit('close')">✕</button>
        </div>
        <div class="sv-tb-grid">
          <button
            type="button"
            class="sv-tb-item"
            :disabled="!store.currentCharacterId"
            @click="openCharacterHub"
          >
            <b>角色档案</b>
            <span>游玩统计与全部存档</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('assetsOpen')">
            <b>皮肤与挂件工坊</b>
            <span>主题皮肤与沙箱挂件</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('worldBooksOpen')">
            <b>世界书</b>
            <span>生效总览与词条管理</span>
          </button>
          <button
            type="button"
            class="sv-tb-item"
            :disabled="!store.currentSessionId"
            @click="openAuthorNote"
          >
            <b>作者注</b>
            <span>会话深度注入</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openPromptInject">
            <b>提示词与预设</b>
            <span>切换 ST 预设与规则</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('scriptsOpen')">
            <b>脚本与正则</b>
            <span>正则开关 / MVU / 脚本</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('quickRepliesOpen')">
            <b>快速回复</b>
            <span>常用快捷语</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('memoryOpen')">
            <b>记忆与压缩</b>
            <span>记忆表与会话总结</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('imageGalleryOpen')">
            <b>艺术画廊</b>
            <span>插画与书页导出</span>
          </button>
          <button type="button" class="sv-tb-item" @click="emit('close'); emit('before-open'); store.openSettingsAt('imageGen')">
            <b>生图工作台</b>
            <span>引擎/画风/DNA</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('groupChatOpen')">
            <b>多角色群聊</b>
            <span>点将与策略</span>
          </button>
          <button
            type="button"
            class="sv-tb-item"
            :disabled="!store.currentSessionId"
            @click="openModal('phoneSimOpen')"
          >
            <b>剧情小手机</b>
            <span>朋友圈/日记/剧场</span>
          </button>
          <button type="button" class="sv-tb-item" @click="openModal('importBundleOpen')">
            <b>综合导入 / 导出</b>
            <span>ST/TT 搬家与备份</span>
          </button>
          <button type="button" class="sv-tb-item is-wide" @click="openAgentPanel">
            <b>Agent 追踪面板</b>
            <span>推理链与工具调用</span>
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.sv-tb-mask {
  position: fixed;
  inset: 0;
  z-index: 58;
  background: rgba(0, 0, 0, 0.42);
  display: flex;
  align-items: flex-end;
  padding-bottom: 0;
}
.sv-tb-sheet {
  width: 100%;
  max-height: 82dvh;
  overflow-y: auto;
  background: var(--sv-surface-elevated);
  border-top: 1px solid var(--sv-line-strong);
  border-radius: 16px 16px 0 0;
  padding: var(--space-3) var(--space-4) calc(var(--space-4) + var(--safe-bottom, 0px));
  box-shadow: var(--shadow-modal);
}
.sv-tb-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-3);
}
.sv-tb-head .sv-icon-btn {
  width: 36px;
  height: 36px;
  min-width: 36px;
  min-height: 36px;
  padding: 0;
}
.sv-tb-title {
  font-family: var(--font-display);
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
}
.sv-tb-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}
.sv-tb-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.sv-tb-item.is-wide {
  grid-column: 1 / -1;
  flex-direction: row;
  align-items: center;
  justify-content: space-between;
}
.sv-tb-item:hover:not(:disabled) {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-tb-item:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.sv-tb-item b {
  font-size: var(--text-sm);
  font-weight: 700;
}
.sv-tb-item span {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
@media (min-width: 768px) {
  .sv-tb-mask {
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
  }
  .sv-tb-sheet {
    width: min(620px, 92vw);
    max-height: 82dvh;
    border: 1px solid var(--sv-line-strong);
    border-radius: var(--radius);
    padding: var(--space-4);
  }
  .sv-tb-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
</style>
