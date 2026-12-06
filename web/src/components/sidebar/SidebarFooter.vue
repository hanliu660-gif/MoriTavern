<script setup lang="ts">
// 侧栏底部:角色卡导入 / 任务附件导入 + 综合设置 + 退出 + 隐藏 file input（C-2A，2026-10-25）。
// 导入能力只在这一处；ChatWindow 空态通过 window 事件复用同一个 file input
// （原实现在 Sidebar setup 顶层注册监听，拆分后随本组件生命周期注册/摘除）。
//
// ATTACH-1（2026-11-03）：**按 appMode 分叉**——角色扮演仍是「导入角色卡」（单文件、
// 只吃 PNG/JSON、导入后自动选中），任务模式改成「导入附件」（任意文件、可多选）。
// 两条路径的差异不是配置，是语义：角色卡是**可执行的实体**（解析后进角色库），
// 附件只是**交给任务的文件**（落盘后由模型按需读取）。故各自一份 file input 与处理函数，
// 而不是给同一个 input 加条件属性——那样 accept/multiple 的默认值会在两模式间互相污染。
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { isAndroid } from '../../platform';
import { useTaskAttachments } from '../../composables/useTaskAttachments';

const store = useAppStore();
const { appMode, currentTaskId } = storeToRefs(store);

const fileInput = ref<HTMLInputElement | null>(null);
const uploadError = ref('');

/** 任务模式的附件入口(与详情面板共享同一份单例状态) */
const attachments = useTaskAttachments();

// ATTFIX-L7:切模式时清空上个模式遗留的导入/附件报错,避免跨模式串显
watch(appMode, () => {
  uploadError.value = '';
  attachments.dismissError();
});

/** 当前是任务模式吗(决定按钮文案、input 属性与选中后的去向) */
const isTaskMode = computed(() => appMode.value === 'task');

/** 附件相关的错误(上传失败 / 超限);与会话内的角色卡导入错误分开显示 */
const attachmentError = computed(() => attachments.lastError.value || uploadError.value);

function pickCharacterFile(): void {
  uploadError.value = '';
  fileInput.value?.click();
}

/**
 * 空态「导入角色卡」入口(UIQ-4):ChatWindow 没有文件输入,导入能力只在本组件;
 * 用一次点击事件复用同一个 file input,不复制导入逻辑,也不新增 store 字段。
 * 事件由用户点击同步触发,浏览器仍视为用户手势,file picker 可正常打开。
 */
function onExternalImportRequest(): void {
  pickCharacterFile();
}
window.addEventListener('kedai:open-character-import', onExternalImportRequest);

async function onFilePicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  uploadError.value = '';
  try {
    await store.uploadCharacter(file);
  } catch (err) {
    uploadError.value = (err as Error).message;
  }
}

// ==================== 任务附件路径 ====================

const taskFileInput = ref<HTMLInputElement | null>(null);

function pickTaskFiles(): void {
  attachments.dismissError();
  taskFileInput.value?.click();
}

/**
 * 任务模式的附件入口。
 *
 * **有时序差**:选中了任务就直传(用户要的是「给这个任务加文件」);没选中任务则
 * 先进待上传队列,由 `TaskComposer.createAndRun` 在创建成功后统一刷上去
 * ——否则用户的点击会落在一个还不存在的 id 上。
 */
async function onTaskFilesPicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const files = Array.from(input.files ?? []);
  input.value = '';
  if (files.length === 0) return;
  const taskId = currentTaskId.value;
  if (taskId) {
    await attachments.uploadTo(taskId, files);
  } else {
    attachments.enqueue(files);
  }
}

/** 任务模式下按钮的文案与提示(按是否选中任务显式区分去向,4 字精简防窄栏截断) */
const taskPickerLabel = computed(() => (currentTaskId.value ? '当前附件' : '添加附件'));
const taskPickerTitle = computed(() =>
  currentTaskId.value
    ? '添加附件到当前任务（任意文件，可多选）'
    : '添加待传附件（任意文件，可多选，创建任务时一并提交）',
);

onBeforeUnmount(() => {
  window.removeEventListener('kedai:open-character-import', onExternalImportRequest);
});
</script>

<template>
  <div class="sv-side-foot sv-side-foot-row">
    <div v-if="attachmentError" class="sv-feedback err sv-side-foot-err">{{ attachmentError }}</div>
    <!-- 角色扮演:导入角色卡(行为与 ATTACH-1 之前逐字一致) -->
    <button
      v-if="!isTaskMode"
      class="sv-btn sv-side-btn sv-side-btn-compact"
      title="导入角色卡(PNG 卡片或 JSON;导入后自动选中)"
      @click="pickCharacterFile"
    >
      <span class="sv-side-btn-ico">
        <svg viewBox="0 0 24 24">
          <path d="M12 5v14" />
          <path d="M5 12h14" />
        </svg>
      </span>
      <span class="sv-side-btn-text">导入<span class="sr-only">角色</span>卡</span>
    </button>
    <!-- 任务模式:导入附件(任意文件、可多选) -->
    <button
      v-else
      class="sv-btn sv-side-btn sv-side-btn-compact"
      :title="taskPickerTitle"
      @click="pickTaskFiles"
    >
      <span class="sv-side-btn-ico">
        <svg viewBox="0 0 24 24">
          <path d="M12 5v14" />
          <path d="M5 12h14" />
        </svg>
      </span>
      <span class="sv-side-btn-text">{{ taskPickerLabel }}</span>
    </button>
    <button
      class="sv-btn primary sv-side-btn sv-side-btn-compact"
      title="综合设置"
      @click="store.settingsOpen = true"
    >
      <span class="sv-side-btn-ico">
        <svg viewBox="0 0 24 24">
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06-.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
        </svg>
      </span>
      <span class="sv-side-btn-text"><span class="sr-only">综合</span>设置</span>
    </button>
    <!-- 角色卡 file input:桌面保留扩展名筛选(含 .charx),Android 不传 accept 防系统选择器把 .json/.charx 灰掉 -->
    <input
      ref="fileInput"
      type="file"
      :accept="isAndroid ? undefined : '.png,.charx,.json,image/png,application/json'"
      class="hidden"
      @change="onFilePicked"
    />
    <!-- 任务附件 file input:**不带 accept**(任何文件)且多选 -->
    <input
      ref="taskFileInput"
      type="file"
      multiple
      class="hidden"
      @change="onTaskFilesPicked"
    />
    <!-- 退出入口收为紧凑图标钮，避免三层大按钮占用侧栏高度；点击照常弹退出确认弹窗 -->
    <button
      class="sv-btn sv-side-btn sidebar-exit"
      title="退出 MoriTavern（会先弹确认）"
      aria-label="退出 MoriTavern"
      @click="store.exitConfirmOpen = true"
    >
      <span class="sv-side-btn-ico">
        <svg viewBox="0 0 24 24">
          <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
          <path d="M16 17l5-5-5-5" />
          <path d="M21 12H9" />
        </svg>
      </span>
      <span class="sr-only">退出 MoriTavern</span>
    </button>
  </div>
</template>

<style scoped>
/* 单行 3 键紧凑底栏（释放 ~100px 纵向空间给角色列表） */
.sv-side-foot-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
  gap: var(--space-1-5);
  align-items: center;
}
.sv-side-foot-err {
  grid-column: 1 / -1;
}
.sv-side-btn-compact {
  min-width: 0;
  height: 36px;
  min-height: 36px;
  margin: 0;
  padding: 0 var(--space-1-5);
  font-size: var(--text-xs);
  justify-content: center;
  white-space: nowrap;
  gap: var(--space-1);
}
.sv-side-btn-compact .sv-side-btn-ico svg {
  width: 14px;
  height: 14px;
}
.sv-side-btn-text {
  overflow: hidden;
  text-overflow: ellipsis;
}
.sidebar-exit {
  width: 36px;
  min-width: 36px;
  height: 36px;
  min-height: 36px;
  margin: 0;
  padding: 0;
  justify-content: center;
  background: transparent;
  border: var(--bw-thin) solid var(--sv-line-strong);
  color: var(--sv-ink-dim);
}
.sidebar-exit:hover {
  border-color: var(--sv-red);
  color: var(--sv-red);
}
</style>
