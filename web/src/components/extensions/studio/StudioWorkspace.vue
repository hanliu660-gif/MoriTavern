<script setup lang="ts">
import { useLocalPanel } from '../../../composables/useLocalPanel';
import type { Pane, Side, Studio } from '../../../extensions/studio/usePluginStudio';
import StudioFiles from './StudioFiles.vue';
import StudioEditor from './StudioEditor.vue';
import StudioAssistant from './StudioAssistant.vue';

const props = defineProps<{ studio: Studio }>();
const { component: Preview, failed: previewFailed, retry: retryPreview } = useLocalPanel(
  () => props.studio.side === 'preview', () => import('./StudioPreview.vue'),
);
const { component: History, failed: historyFailed, retry: retryHistory } = useLocalPanel(
  () => props.studio.side === 'history', () => import('./StudioHistory.vue'),
);
const tabs: { id: Pane; label: string }[] = [
  { id: 'files', label: '文件' }, { id: 'edit', label: '编辑' }, { id: 'assistant', label: 'AI 制作' },
  { id: 'preview', label: '预览' }, { id: 'history', label: '版本' },
];
const sideTabs = tabs.filter((t): t is { id: Side; label: string } => t.id !== 'files' && t.id !== 'edit');
</script>

<template>
  <div class="ms-work" :data-pane="studio.pane" :data-side="studio.side">
    <nav class="ms-tabs ms-small-tabs" aria-label="切换工作区">
      <button
        v-for="tab in tabs" :key="tab.id" type="button" :aria-pressed="studio.pane === tab.id"
        @click="studio.openPane(tab.id)">{{ tab.label }}</button>
    </nav>
    <StudioFiles :studio="studio" />
    <StudioEditor :studio="studio" />
    <aside class="ms-side">
      <nav class="ms-tabs ms-wide-tabs" aria-label="辅助面板">
        <button
          v-for="tab in sideTabs" :key="tab.id" type="button" :aria-pressed="studio.side === tab.id"
          @click="studio.openPane(tab.id)">{{ tab.label }}</button>
      </nav>
      <StudioAssistant v-show="studio.side === 'assistant'" :studio="studio" />
      <template v-if="studio.side === 'preview'">
        <Preview v-if="Preview" :studio="studio" />
        <div v-else-if="previewFailed" role="alert" class="ms-body ms-scroll">
          未能加载预览面板，编辑内容仍在。
          <button type="button" class="ms-btn" @click="retryPreview">重试预览面板</button>
        </div>
        <p v-else role="status" class="ms-body">正在加载预览面板…</p>
      </template>
      <template v-if="studio.side === 'history'">
        <History v-if="History" :studio="studio" />
        <div v-else-if="historyFailed" role="alert" class="ms-body ms-scroll">
          未能加载版本列表，编辑内容仍在。
          <button type="button" class="ms-btn" @click="retryHistory">重试版本列表</button>
        </div>
        <p v-else role="status" class="ms-body">正在加载版本列表…</p>
      </template>
    </aside>
  </div>
</template>
