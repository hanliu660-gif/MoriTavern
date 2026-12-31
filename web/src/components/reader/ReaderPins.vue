<script setup lang="ts">
import { nextTick, ref } from 'vue';
import { availableTools, pinLimit } from './toolbox';
import Icon from './Icon.vue';

const props = defineProps<{
  pins: string[]; temporary: boolean; label: (id: string) => string; icon: (id: string) => string;
}>();
const emit = defineEmits<{ save: [ids: string[]]; custom: [] }>();
const editor = ref<HTMLElement>();
function change(id: string, move?: number) {
  const next = [...props.pins];
  const at = next.indexOf(id);
  if (at < 0 && next.length < pinLimit) next.push(id);
  else if (at >= 0) {
    next.splice(at, 1);
    if (move) next.splice(at + move, 0, id);
  } else return;
  emit('save', next);
  void nextTick(() => {
    const row = editor.value?.querySelector<HTMLElement>('[data-pin="' + id + '"]');
    if (!row?.contains(row.ownerDocument.activeElement)) {
      (row?.querySelector<HTMLElement>('button:enabled') ?? row)?.focus();
    }
  });
}
</script>

<template>
  <section ref="editor" class="pinEditor">
    <div class="boxHead">
      <h3 aria-live="polite">已固定 · {{ pins.length }} / {{ pinLimit }}</h3>
      <button class="linky" @click="emit('custom')">管理输入框快捷栏</button>
    </div>
    <p v-if="temporary" role="status" class="tip">浏览器无法保存，改动仅在本次阅读中有效。</p>
    <div v-for="(id, i) in pins" :key="id" class="row fav" :data-pin="id">
      <Icon :name="icon(id)" :size="17" /><span>{{ label(id) }}</span>
      <button v-if="i" class="ib" :aria-label="'上移' + label(id)" @click="change(id, -1)"><Icon name="arrow-up" /></button>
      <button v-if="i + 1 < pins.length" class="ib" :aria-label="'下移' + label(id)" @click="change(id, 1)"><Icon name="arrow-down" /></button>
      <button class="ib" :aria-label="'取消固定' + label(id)" @click="change(id)"><Icon name="pin-off" /></button>
    </div>
    <h3>{{ pins.length === pinLimit ? '已满，取消一项后可继续添加' : '添加到我的常用' }}</h3>
    <button
v-for="id in availableTools.filter(k => !pins.includes(k))" :key="id" class="row option"
      :data-pin="id" :disabled="pins.length >= pinLimit" @click="change(id)">
      <Icon :name="icon(id)" /><span class="names">{{ label(id) }}</span><Icon name="plus" />
    </button>
  </section>
</template>
