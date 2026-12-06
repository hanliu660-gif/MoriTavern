<script setup lang="ts">
// 沙箱前端小挂件弹窗容器：隔离渲染已安装的 widget 扩展（sandbox="allow-scripts"），
// 通过受控 postMessage 桥提供「填入聊天输入框」与「轻提示」能力，绝不开放宿主 DOM 写权限。
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { getExtensionEntry } from '../api/extensions';
import { useDialogFocus } from '../composables/useDialogFocus';
import { showToast } from '../composables/useFeedback';

const props = defineProps<{
  open: boolean;
  extensionId: string | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const modalMask = ref<HTMLElement | null>(null);
const iframeRef = ref<HTMLIFrameElement | null>(null);
const loading = ref(false);
const errorMsg = ref('');
const title = ref('扩展挂件');
const htmlDoc = ref('');

const close = (): void => emit('close');
useDialogFocus(modalMask, close);

function onWidgetMessage(ev: MessageEvent): void {
  if (!props.open || !iframeRef.value || ev.source !== iframeRef.value.contentWindow) return;
  const data = ev.data as { channel?: string; type?: string; text?: string; kind?: string } | null;
  if (!data || data.channel !== 'mori-widget') return;
  if (data.type === 'insert-input' && typeof data.text === 'string') {
    const textarea = document.querySelector<HTMLTextAreaElement>(
      '.sv-chat-input textarea, textarea.sv-input, textarea[placeholder*="输入消息"]',
    );
    if (textarea) {
      const next = textarea.value ? `${textarea.value}\n${data.text}` : data.text;
      textarea.value = next;
      textarea.dispatchEvent(new Event('input', { bubbles: true }));
      showToast('已将挂件内容填入聊天输入框', 'success');
    } else if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(data.text);
      showToast('已复制挂件内容到剪贴板', 'success');
    }
  } else if (data.type === 'toast' && typeof data.text === 'string') {
    const kind = data.kind === 'error' || data.kind === 'success' ? data.kind : 'info';
    showToast(data.text, kind);
  }
}

async function loadWidget(): Promise<void> {
  if (!props.extensionId) return;
  loading.value = true;
  errorMsg.value = '';
  htmlDoc.value = '';
  try {
    const res = await getExtensionEntry(props.extensionId);
    title.value = res.entry.name || props.extensionId;
    htmlDoc.value = res.entry.html || '<p style="padding:16px">挂件入口为空</p>';
  } catch (e: unknown) {
    errorMsg.value = `加载挂件失败：${e instanceof Error ? e.message : String(e)}`;
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.open, props.extensionId] as const,
  ([isOpen, id]) => {
    if (isOpen && id) void loadWidget();
  },
  { immediate: true },
);

onMounted(() => window.addEventListener('message', onWidgetMessage));
onBeforeUnmount(() => window.removeEventListener('message', onWidgetMessage));
</script>

<template>
  <div
    v-if="props.open"
    ref="modalMask"
    class="sv-modal-mask"
    role="dialog"
    aria-modal="true"
    :aria-label="title"
    @click.self="close"
  >
    <div class="sv-modal ext-widget-modal">
      <div class="sv-modal-head">
        <h3 class="sv-modal-title">{{ title }}</h3>
        <button type="button" class="sv-icon-btn" aria-label="关闭挂件" @click="close">✕</button>
      </div>
      <div v-if="errorMsg" class="sv-feedback err">{{ errorMsg }}</div>
      <div v-else-if="loading" class="sv-note">正在沙箱内加载挂件…</div>
      <iframe
        v-else
        ref="iframeRef"
        class="ext-widget-frame"
        sandbox="allow-scripts"
        referrerpolicy="no-referrer"
        :srcdoc="htmlDoc"
        :title="title"
      />
    </div>
  </div>
</template>

<style scoped>
.ext-widget-modal {
  width: min(560px, 94vw);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.ext-widget-frame {
  width: 100%;
  height: 360px;
  border: 1px solid var(--sv-line);
  border-radius: 10px;
  background: var(--sv-surface);
}
</style>
