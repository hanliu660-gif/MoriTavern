<script setup lang="ts">
import { computed, ref } from 'vue';
import { useDialogFocus } from '../../../composables/useDialogFocus';
import { usePluginMediaPicker } from '../../../extensions/picker';

const { current, accept, chosen, reading, error, choose, cancel, submit } = usePluginMediaPicker();
const root = ref<HTMLElement | null>(null);
const label = computed(() => current.value?.kind === 'audio' ? '音频' : '图片');
useDialogFocus(root, cancel);
function selectFile(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const file = event.target.files?.[0];
  event.target.value = '';
  if (!current.value || event.target.dataset.request !== String(current.value.id)) return;
  void choose(file);
}
</script>

<template>
  <div v-if="current" :key="current.id" class="sv-modal-mask media-mask" @click.self="cancel">
    <section
      ref="root" class="sv-modal media-sheet" role="dialog" aria-modal="true" tabindex="-1"
      aria-labelledby="plugin-media-title" aria-describedby="plugin-media-scope">
      <header class="sv-modal-head media-head">
        <h2 id="plugin-media-title">选择{{ label }}交给插件</h2>
      </header>
      <div class="sv-modal-body media-body">
        <p id="plugin-media-scope">
          插件「<strong><bdi>{{ current.name }}</bdi></strong>」请求{{ current.kind === 'image' ? '一张图片' : '一段音频' }}。仅本次授权，点击“交给插件”后，它会收到所选文件的文件名和内容。
        </p>
        <p class="media-types">{{ current.kind === 'image' ? 'PNG、JPEG、WebP' : 'MP3、WAV' }} · 不超过 1 MiB</p>
        <label class="media-button media-select" :class="{ reading }">
          {{ chosen ? '重新选择' : '从本机选择' + label }}
          <input
            type="file" :accept="accept" :disabled="reading" :aria-label="'选择' + label"
            :data-request="current.id" @change="selectFile">
        </label>
        <p v-if="error" class="media-error" role="alert">{{ error }}</p>
        <p v-else-if="reading" role="status">正在读取文件…</p>
        <p v-else-if="chosen" role="status">已选 · <bdi>{{ chosen.name }}</bdi></p>
      </div>
      <footer class="media-footer">
        <button type="button" class="media-button" data-dialog-initial @click="cancel">取消</button>
        <button type="button" class="media-button primary" data-picker-submit :disabled="!chosen || reading" @click="submit">交给插件</button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.media-mask { z-index: calc(var(--z-modal) + 2); }
.media-sheet {
  width: min(28rem, 94vw); max-height: min(90vh, calc(100dvh - var(--safe-top, 0px) - var(--safe-bottom, 0px) - 2rem));
  color: var(--sv-ink); font: 1rem/1.65 var(--font-body); overflow-wrap: anywhere;
}
.media-head { flex-shrink: 0; }
.media-head h2 { margin: 0; font-size: 1.1rem; }
.media-body { min-height: 0; overflow: auto; overscroll-behavior: contain; }
.media-body :where(p) { margin: 0; }
.media-body > * + * { margin-block-start: .8rem; }
.media-types { font-size: .9rem; color: var(--sv-ink-dim); }
.media-error { color: var(--sv-red-deep); }
.media-button {
  display: flex; justify-content: center; align-items: center;
  min-height: 2.75rem; padding: .55rem 1rem;
  color: var(--sv-ink); background: var(--sv-surface-elevated);
  border: 1px solid var(--sv-line-strong); border-radius: .65rem;
  font: inherit; font-size: .95rem; cursor: pointer;
}
.media-select { position: relative; overflow: hidden; }
.media-select input { position: absolute; inset: 0; opacity: 0; width: 100%; height: 100%; cursor: pointer; }
.media-footer {
  flex-shrink: 0; display: flex; justify-content: flex-end; gap: var(--space-2); padding: var(--space-4);
  border-block-start: 1px solid var(--sv-line);
}
.media-button.primary { color: var(--sv-accent-fg); background: var(--sv-accent); border-color: var(--sv-accent); }
.media-button:disabled, .reading { opacity: .55; cursor: default; }
.media-button:focus-visible, .media-select:focus-within { outline: var(--focus-ring); outline-offset: .1rem; }
</style>
