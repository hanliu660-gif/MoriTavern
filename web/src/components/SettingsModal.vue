<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue';
import { guardConnectionExit } from '../composables/useConnectionEdits';
import ReaderParams from './reader/ReaderParams.vue';
import { isDataTab, isModelTab } from './settings/settingsRoutes';
import { lazyModal } from '../asyncModal';
import { useDataManager } from '../composables/useDataManager';

const ConnectionProfilesSection = lazyModal(() => import('./settings/ConnectionProfilesSection.vue'), '设置区:连接配置', 'settingsOpen');
const GenParamsSection = lazyModal(() => import('./settings/GenParamsSection.vue'), '设置区:回复设置', 'settingsOpen');
const TutorialSection = lazyModal(() => import('./settings/TutorialSection.vue'), '使用指南', 'settingsOpen');
const QuickReplies = lazyModal(() => import('./QuickRepliesModal.vue'), '快速回复', 'settingsOpen');
const ExtensionManager = defineAsyncComponent(() => import('./extensions/ExtensionManager.vue'));
// 用户设定(USERPERSONA-1):角色扮演专属的全局用户角色配置
const UserPersonaSection = lazyModal(() => import('./settings/UserPersonaSection.vue'), '设置区:用户设定', 'settingsOpen');
const ImageGenSection = lazyModal(() => import('./settings/ImageGenSection.vue'), '设置区:生图工作台', 'settingsOpen');
const TtsSection = lazyModal(() => import('./settings/TtsSection.vue'), '设置区:语音朗读 TTS', 'settingsOpen');
const DataManagementSection = lazyModal(() => import('./settings/DataManagementSection.vue'), '设置区:数据与备份', 'settingsOpen');
const SyncSection = lazyModal(() => import('./settings/SyncSection.vue'), '设置区:多端同步', 'settingsOpen');
// 数据位置(2026-11 盘符选择):当前根/四目录展示 + 更改(迁移后需重启)
const DataLocationSection = lazyModal(() => import('./settings/DataLocationSection.vue'), '设置区:数据位置', 'settingsOpen');
const UiSection = lazyModal(() => import('./settings/UiSection.vue'), '设置区:通知与工具', 'settingsOpen');
const EmbeddingSection = lazyModal(() => import('./settings/EmbeddingSection.vue'), '设置区:向量化模型', 'settingsOpen');
const UpdatesSection = lazyModal(() => import('./settings/UpdatesSection.vue'), '设置区:版本与更新', 'settingsOpen');
const AboutSection = lazyModal(() => import('./settings/AboutSection.vue'), '设置区:关于', 'settingsOpen');

const props = withDefaults(defineProps<{
  activeSection?: string;
  resetConnections?: number;
  reader?: boolean;
}>(), {
  activeSection: 'connections',
  resetConnections: 0,
});

// ===== 跨 section 共享的业务状态(在壳创建一次,经 prop 传入,避免重复实例化导致状态分叉) =====
// 数据管理区 + 界面区共享
const dataManager = useDataManager();

/**
 * 懒加载门禁:记录已访问分区,首次切到才挂载对应异步分区(触发 chunk 加载);
 * 挂载后常驻(:show 切显隐),切 tab 不丢分区本地编辑态。
 */
// 两页是同一个编辑区。翻页保留草稿，只有离开整个编辑区才询问一次。
const connectionChanges = ref<string[]>([]);
const replyChanges = ref<string[]>([]);
const connectionBusy = ref(false);
const replyBusy = ref(false);
function onConnectionEdit(groups: string[], busy: boolean) {
  connectionChanges.value = groups;
  connectionBusy.value = busy;
}
function onReplyEdit(groups: string[], busy: boolean) {
  replyChanges.value = groups;
  replyBusy.value = busy;
}
guardConnectionExit(
  computed(() => [...connectionChanges.value, ...replyChanges.value]),
  computed(() => connectionBusy.value || replyBusy.value),
);

const visitedSections = ref<ReadonlySet<string>>(new Set([props.activeSection]));
watch(() => props.resetConnections, () => {
  if (!isModelTab(props.activeSection)) {
    const next = new Set(visitedSections.value);
    next.delete('connections');
    next.delete('api');
    visitedSections.value = next;
  }
});
const dataVisited = computed(() => [...visitedSections.value].some(isDataTab));
watch(
  () => props.activeSection,
  (s) => {
    if (!visitedSections.value.has(s)) {
      visitedSections.value = new Set(visitedSections.value).add(s);
    }
  },
);

</script>

<template>
  <!-- 仅渲染内容区,供阅读器分区嵌入(按 activeSection 切换显示;
       懒加载分区首次切到才挂载,挂载后常驻由 :show 控制显隐) -->
  <div class="sv-settings-embedded">
    <ConnectionProfilesSection v-if="visitedSections.has('connections')" :show="activeSection === 'connections'" managed @pending="onConnectionEdit" />
    <ReaderParams v-if="activeSection === 'api'" />
    <GenParamsSection v-if="visitedSections.has('api')" :show="activeSection === 'api'" managed @pending="onReplyEdit" />
    <QuickReplies v-if="activeSection === 'quickReplies'" embedded />
    <TutorialSection v-if="visitedSections.has('tutorial')" :show="activeSection === 'tutorial'" />
    <ExtensionManager v-if="visitedSections.has('extensions')" v-show="props.activeSection === 'extensions'" />
    <UserPersonaSection v-if="visitedSections.has('userPersona')" :show="props.activeSection === 'userPersona'" />
    <ImageGenSection v-if="visitedSections.has('imageGen')" :show="props.activeSection === 'imageGen'" />
    <TtsSection v-if="visitedSections.has('tts')" :show="props.activeSection === 'tts'" />
    <DataManagementSection
      v-if="dataVisited"
      :show="isDataTab(activeSection)"
      :reader="reader"
      :tab="isDataTab(activeSection) ? activeSection : undefined"
    >
      <template #sync="{ visible }">
        <SyncSection v-if="visitedSections.has('sync')" :show="visible" />
      </template>
      <template #local="{ visible }">
        <DataLocationSection v-if="visitedSections.has('storage')" :show="visible" />
      </template>
    </DataManagementSection>
    <EmbeddingSection v-if="visitedSections.has('embedding')" :show="props.activeSection === 'embedding'" />
    <UiSection v-if="visitedSections.has('ui')" :state="dataManager" :show="props.activeSection === 'ui'" />
    <UpdatesSection v-if="visitedSections.has('updates')" :show="props.activeSection === 'updates'" />
    <AboutSection v-if="visitedSections.has('about')" :show="props.activeSection === 'about'" />
  </div>
</template>

<style scoped>
/* 各设置分区经 v-show 显隐切换时自动触发轻柔入场，与左侧导航切换质感一致 */
.sv-settings-embedded > :deep(*) {
  animation: sv-list-in var(--dur-fast) var(--ease-out);
}
</style>
