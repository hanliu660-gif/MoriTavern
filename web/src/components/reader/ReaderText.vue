<script setup lang="ts">
import { computed } from 'vue';
import MarkdownIt from 'markdown-it';
import { stripProtocolBlocks } from '../../utils/messageText';

const props = defineProps<{ text: string; mine: boolean }>();
const plain = computed(() => props.mine ? props.text : stripProtocolBlocks(props.text));
// 原稿的小段叙事沿用逐行排版。阅读区禁用原生标签、图片和自动链接，互动卡片由独立沙箱处理。
const formatted = computed(() => {
  const source = plain.value;
  if (!/[*_`~]|^ {0,3}(?:#{1,6} |[-+>] |\d+\. )|\]\(|\| *:?-{3}/m.test(source)) return '';
  return render(source);
});
</script>
<script lang="ts">
const reader = new MarkdownIt({ html: false, linkify: false, breaks: true }).disable('image');
reader.renderer.rules.link_open = (tokens, idx, options, _env, self) => {
  tokens[idx].attrSet('target', '_blank');
  tokens[idx].attrSet('rel', 'noopener noreferrer');
  return self.renderToken(tokens, idx, options);
};
function render(source: string) { return reader.render(source); }
</script>
<template>
  <!-- 仅渲染上方独立 MarkdownIt 实例的输出。禁用 HTML 和图片，不加载插件。 -->
  <!-- eslint-disable-next-line vue/no-v-html -->
  <div v-if="formatted" class="prose readerMarkdown" v-html="formatted" />
  <div v-else class="prose">
    <div v-for="(line,i) in plain.split(/\r?\n/)" :key="i" :class="{ line: /^「.+」$/u.test(line.trim()) }">{{ line }}<br v-if="!line" /></div>
  </div>
</template>
