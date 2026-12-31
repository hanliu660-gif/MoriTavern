<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { isAndroid } from '../../platform';
import { activatePreset, importPresetFile } from '../../api/presets';
import { getPromptInject } from '../../api/settings';
import { useCharacterPresets } from '../../stores/characterPresets';
import type { Chat } from './menu';
import { builtinName, currentPreset, globalPresetId } from './readerPreset';
import Icon from './Icon.vue';

const { chat } = defineProps<{ chat: Chat }>();
const { store, presetList, activeCharPresetId } = chat;
const library = useCharacterPresets();
const fileInput = ref<HTMLInputElement>();
const loading = ref(true);
const ready = ref(false);
const busy = ref(false);
const error = ref('');
const notice = ref('');
const selected = computed(() => currentPreset(chat));
const choices = computed(() => [{ id: '', name: builtinName }, ...presetList.value]);
const locked = computed(() => busy.value || store.generating);
defineExpose({ busy });

async function load() {
  loading.value = true;
  error.value = '';
  try {
    const [config] = await Promise.all([getPromptInject(), library.refresh()]);
    store.applyPromptInjectConfig(config);
    ready.value = true;
  } catch {
    error.value = '读取预设失败，请重试。';
  } finally {
    loading.value = false;
  }
}
onMounted(load);

async function unbind() {
  if (locked.value || !activeCharPresetId.value) return;
  busy.value = true;
  error.value = notice.value = '';
  try { await chat.onPickCharacterPreset(null); }
  finally { busy.value = false; }
}

async function choose(id: string) {
  if (locked.value || !store.promptInject || id === selected.value.id) return;
  const cid = store.currentCharacterId;
  const bound = activeCharPresetId.value;
  error.value = notice.value = '';
  busy.value = true;
  try {
    if (id !== globalPresetId(store.promptInject)) {
      if (id) {
        const result = await activatePreset(id);
        store.applyPromptInjectConfig(result.config);
        presetList.value = result.presets;
      } else {
        // 切回自带时只提交选择，不读取或回传任何提示词正文。
        presetList.value = await store.activateDefaultPreset();
      }
    }
    if (cid && bound) {
      try {
        await library.bind(cid, null);
      } catch {
        error.value = '已设置全局预设，但解除角色绑定失败。当前角色仍使用原预设，请重试。';
        return;
      }
    }
    void store.loadPresetRegexScripts(store.currentCharacterId);
  } catch {
    error.value = '切换预设失败，请重试。';
  } finally {
    busy.value = false;
  }
}

async function upload(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || locked.value) return;
  busy.value = true;
  error.value = notice.value = '';
  try {
    const result = await importPresetFile(file, { activate: false });
    presetList.value = result.presets;
    notice.value = '已导入「' + result.preset.name + '」，点选即可使用。';
  } catch {
    error.value = '导入失败，请选择酒馆预设 JSON 文件（最大 30 MB）。';
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="readerPreset" :aria-busy="busy || loading">
    <p v-if="loading" class="tip" role="status">正在读取预设…</p>
    <p v-if="error" class="tip presetError" role="alert">{{ error }}</p>
    <button v-if="!ready && !loading" class="outline" @click="load">重新加载</button>
    <template v-if="ready">
      <template v-if="activeCharPresetId">
        <p class="tip">当前角色已绑定预设。选择下方其他预设，会解除当前绑定并更改全局预设。</p>
        <button class="outline full" data-action="unbind" :disabled="locked" @click="unbind">跟随全局预设</button>
      </template>
      <p v-else-if="selected.id === null" class="tip">当前预设未关联到库。选择下方预设即可切换。</p>
      <div role="group" aria-label="选择预设">
        <button
          v-for="item in choices" :key="item.id" class="row option presetChoice"
          :class="{ selected: selected.id === item.id }" :aria-pressed="selected.id === item.id"
          :disabled="locked" @click="choose(item.id)">
          <Icon :name="item.id ? 'file-json' : 'scroll-text'" :size="22" />
          <span class="names"><b>{{ item.name || '未命名预设' }}</b><small>{{ item.id ? '已导入' : '森屿自带' }}</small></span>
          <span v-if="selected.id === item.id" class="presetMark"><Icon name="check" :size="16" />使用中</span>
        </button>
      </div>
      <input ref="fileInput" type="file" hidden :accept="isAndroid ? undefined : '.json,application/json'" @change="upload" />
      <button class="outline full presetImport" :disabled="locked" @click="fileInput?.click()">
        <Icon name="file-up" />导入预设 <small>JSON</small>
      </button>
      <p v-if="notice" role="status" class="tip">{{ notice }}</p>
    </template>
  </div>
</template>
