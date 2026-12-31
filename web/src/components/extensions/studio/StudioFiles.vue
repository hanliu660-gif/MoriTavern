<script setup lang="ts">
import { computed, ref } from 'vue';
import { isAndroid } from '../../../platform';
import type { Studio } from '../../../extensions/studio/usePluginStudio';
import { fileSize, sizeLabel } from '../../../extensions/studio/files';
import Icon from '../../reader/Icon.vue';

const props = defineProps<{ studio: Studio }>();
const s = props.studio;
const creating = ref(false);
const textPath = ref('');
const resource = ref<File | null>(null);
const assetPath = ref('');
const replacing = computed(() => s.work?.files.some(f => f.path === assetPath.value && f.base64 !== undefined));
const total = computed(() => s.work?.files.reduce((sum, item) => sum + fileSize(item), 0) ?? 0);

function create() {
  const path = textPath.value;
  if (!s.changeFile(null, { path, text: path.endsWith('.json') ? '{}\n' : '' })) return;
  creating.value = false;
  textPath.value = '';
}
function choose(e: Event) {
  if (!(e.target instanceof HTMLInputElement)) return;
  const input = e.target;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  resource.value = file;
  assetPath.value = 'assets/' + file.name;
}
async function add() {
  const current = resource.value;
  if (current && await s.addResource(current, assetPath.value, !!replacing.value)) resource.value = null;
}
</script>

<template>
  <section class="ms-files ms-scroll" aria-label="包内文件">
    <header class="ms-body ms-file-summary">
      <h3 class="ms-subhead">插件文件</h3>
      <span class="ms-note">{{ s.work?.files.length }} / 64 项 · {{ sizeLabel(total) }}</span>
    </header>
    <ul class="ms-paths">
      <li v-for="item in s.work?.files" :key="item.path">
        <button
          type="button" :aria-pressed="item.path === s.activePath" :aria-label="'打开 ' + item.path"
          :title="item.path + ' · ' + sizeLabel(fileSize(item))" @click="s.selectFile(item.path)">
          <Icon :name="item.base64 ? 'paperclip' : 'notebook-pen'" :size="16" />
          <span>{{ item.path }}</span>
        </button>
      </li>
    </ul>
    <div class="ms-body ms-file-tools">
      <button v-if="!creating" type="button" class="ms-btn" :disabled="s.locked" @click="creating = true">
        <Icon name="plus" :size="16" />新建文本
      </button>
      <form v-else class="ms-form" @submit.prevent="create">
        <label>文件路径<input
          v-model="textPath" class="ms-input" aria-label="新文件路径" required
          placeholder="ui/panel.json" maxlength="120" :disabled="s.locked"></label>
        <p class="ms-note">支持 README.md、ui/*.json、locales/*.json。</p>
        <button type="submit" class="ms-btn ms-primary" :disabled="s.locked || !textPath">创建文件</button>
        <button type="button" class="ms-btn" @click="creating = false">取消新建</button>
      </form>
      <label class="ms-btn ms-upload" :class="{ 'ms-disabled': !!s.busy }">
        <Icon name="paperclip" :size="16" />{{ resource ? '重新选择' : '添加资源' }}
        <input type="file" :accept="isAndroid ? undefined : '.png,.jpg,.jpeg,.webp,.mp3,.wav'" aria-label="选择本机资源" :disabled="!!s.busy" @change="choose">
      </label>
      <form v-if="resource" class="ms-form" @submit.prevent="add">
        <label>包内位置<input
          v-model="assetPath" class="ms-input" aria-label="资源路径" required
          maxlength="120" :disabled="!!s.busy"></label>
        <p class="ms-note">{{ sizeLabel(resource.size) }} · {{ resource.name }}</p>
        <p v-if="replacing" class="ms-risk">此路径已有资源，替换后可以撤销。</p>
        <button type="submit" class="ms-btn ms-primary" :disabled="!!s.busy || !assetPath">
          {{ replacing ? '替换资源' : '导入资源' }}
        </button>
        <button type="button" class="ms-btn" :disabled="!!s.busy" @click="resource = null">取消导入</button>
      </form>
      <p class="ms-note">图片支持 PNG、JPG、WebP，音频支持 MP3、WAV。单个资源上限 2 MiB，全部文件共 6 MiB。</p>
    </div>
  </section>
</template>
