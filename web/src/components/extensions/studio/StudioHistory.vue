<script setup lang="ts">
import type { Studio } from '../../../extensions/studio/usePluginStudio';
import { VERSION_LIMIT } from '../../../extensions/studio/drafts';

defineProps<{ studio: Studio }>();
const date = new Intl.DateTimeFormat('zh-CN', {
  month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit',
});
</script>

<template>
  <section class="ms-scroll ms-body" aria-label="版本记录">
    <div class="ms-bar ms-between">
      <h3 class="ms-subhead">本机版本</h3>
      <button type="button" class="ms-btn" :disabled="!!studio.busy" @click="studio.save(true)">另存副本</button>
    </div>
    <p class="ms-note">保留最近 {{ VERSION_LIMIT }} 个版本，包含制作说明与已采纳的提案摘要。恢复后可以撤销。</p>
    <p v-if="!studio.head" class="ms-placeholder">点击“保存版本”即可留下第一个版本。</p>
    <ol v-else class="ms-list">
      <li v-for="item in studio.head.versions" :key="item.revision" class="ms-record">
        <div>
          <strong>{{ item.revision }} · {{ item.label }}</strong>
          <small>{{ date.format(item.time) }}</small>
        </div>
        <button
          type="button" class="ms-btn" :aria-label="'恢复版本 ' + item.revision"
          :disabled="!!studio.busy || (item.revision === studio.head.revision && !studio.dirty)"
          @click="studio.restore(item.revision)">恢复</button>
      </li>
    </ol>
  </section>
</template>
