<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import type { Studio } from '../../../extensions/studio/usePluginStudio';
import { fileKind, fileSize, requiredFile, sizeLabel } from '../../../extensions/studio/files';

const props = defineProps<{ studio: Studio }>();
const s = props.studio;
const editor = ref<HTMLTextAreaElement | null>(null);
const renaming = ref(false);
const newPath = ref('');
const position = ref(1);
const media = computed(() => {
  if (!s.file?.base64) return null;
  const mime = fileKind(s.file.path);
  return { src: 'data:' + mime + ';base64,' + s.file.base64, image: mime.startsWith('image/') };
});
const editable = computed({
  get: () => s.file?.text ?? '',
  set: (value: string) => s.editText(s.activePath, value),
});
watch(() => s.activePath, () => {
  position.value = 1;
  renaming.value = false;
});
function rename() {
  if (!s.file) return;
  if (s.changeFile(s.activePath, { ...s.file, path: newPath.value })) renaming.value = false;
}
function readPosition() {
  const el = editor.value;
  if (el) position.value = el.value.slice(0, el.selectionStart).split('\n').length;
}
async function focusLine(line: number) {
  s.selectFile('main.js');
  await nextTick();
  const el = editor.value;
  if (!el) return;
  const lines = el.value.split('\n');
  const start = lines.slice(0, line - 1).reduce((sum, item) => sum + item.length + 1, 0);
  el.focus();
  el.setSelectionRange(start, start + (lines[line - 1]?.length ?? 0));
  el.scrollTop = Math.max(0, (line - 3) * (Number.parseFloat(getComputedStyle(el).lineHeight) || 24));
  position.value = line;
}
function shortcut(e: KeyboardEvent) {
  if (e.isComposing || !(e.ctrlKey || e.metaKey) || e.altKey) return;
  const key = e.key.toLowerCase();
  if (!['s', 'z', 'y'].includes(key)) return;
  e.preventDefault();
  if (key === 's') void s.save();
  else if (key === 'y' || e.shiftKey) s.redo();
  else s.undo();
}
</script>

<template>
  <section class="ms-editor" aria-label="手动编辑">
    <header class="ms-editor-head">
      <span class="ms-path">{{ s.activePath }}</span>
      <div class="ms-bar">
        <button type="button" class="ms-btn ms-quiet" :disabled="!s.canUndo || s.locked" @click="s.undo()">撤销</button>
        <button type="button" class="ms-btn ms-quiet" :disabled="!s.canRedo || s.locked" @click="s.redo()">重做</button>
        <template v-if="!requiredFile(s.activePath)">
          <button
            type="button" class="ms-btn ms-quiet" aria-label="重命名当前文件" :disabled="s.locked"
            @click="renaming = true; newPath = s.activePath">改名</button>
          <button
            type="button" class="ms-btn ms-quiet ms-risk" aria-label="移除当前文件" :disabled="!!s.busy"
            @click="s.removeFile(s.activePath)">移除</button>
        </template>
      </div>
    </header>
    <form v-if="renaming" class="ms-bar ms-rename" @submit.prevent="rename">
      <input v-model="newPath" aria-label="修改文件路径" class="ms-input" :disabled="s.locked" required maxlength="120">
      <button type="submit" class="ms-btn" :disabled="s.locked || !newPath || newPath === s.activePath">确认改名</button>
      <button type="button" class="ms-btn" @click="renaming = false">取消改名</button>
    </form>
    <p v-if="s.activePath === 'manifest.json'" class="ms-note ms-editor-note">
      在 name 里设置插件显示名称。若希望和原插件同时安装，请在这里修改 id。
    </p>
    <textarea
      v-if="s.file?.text !== undefined" :key="s.activePath" ref="editor" v-model="editable"
      class="ms-code" aria-label="文件正文" :readonly="s.locked" autocapitalize="off" autocorrect="off"
      autocomplete="off" spellcheck="false" wrap="off" @keydown="shortcut"
      @keyup="readPosition" @click="readPosition" @select="readPosition" @input="readPosition" />
    <div v-else-if="media" class="ms-media">
      <img v-if="media.image" :src="media.src" :alt="s.activePath">
      <audio v-else controls preload="none" :src="media.src" :aria-label="s.activePath" />
      <p class="ms-note">脚本中请按完整包内路径引用此资源。</p>
    </div>
    <footer class="ms-editor-foot">
      <span v-if="s.file?.text !== undefined">第 {{ position }} 行 · UTF-8</span>
      <span>{{ s.file && sizeLabel(fileSize(s.file)) }}</span>
    </footer>
    <div v-if="s.issues.length" class="ms-problems ms-scroll" aria-label="脚本检查结果">
      <button
        v-for="(issue, i) in s.issues" :key="i" type="button" class="ms-issue"
        :class="{ 'ms-risk': issue.severity === 'error' }" @click="focusLine(issue.line)">
        main.js 第 {{ issue.line }} 行 · {{ issue.message }}
      </button>
    </div>
  </section>
</template>
