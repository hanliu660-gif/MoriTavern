<script setup lang="ts">
import { useComposerDraftsStore } from '../../stores/composerDrafts';
import { inTauri } from '../../platform';

defineProps<{ editing: boolean }>();
defineEmits<{ stay: []; leave: [] }>();
const drafts = useComposerDraftsStore().exitDrafts();
</script>

<template>
  <p class="tip">{{ inTauri ? '已保存的消息会保留。' : '离开后会隐藏聊天，随时可以回到酒馆。关闭此标签页前请检查草稿。' }}</p>
  <p v-if="drafts.text === 'unsafe'" role="alert">部分草稿未能确认保存，请先复制重要文字。</p>
  <p v-else-if="drafts.text === 'saved'" class="tip">聊天草稿文字已保存在本机。</p>
  <p v-if="drafts.attachments" class="tip">关闭后需要重新添加未发送的附件。</p>
  <p v-if="editing" class="tip">你有尚未保存的消息编辑。</p>
  <button class="outline full" @click="$emit('stay')">继续阅读</button>
  <button class="dangerFill full" @click="$emit('leave')">退出酒馆</button>
</template>
