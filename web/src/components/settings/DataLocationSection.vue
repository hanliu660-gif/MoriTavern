<script setup lang="ts">
// Windows 可选盘符，Android 显示当前资料库，另提供可选的旧库导入。
// 更改会迁移旧数据并要求重启(SQLite 与数据根在服务启动期绑定,运行期不能热切换)。
import { computed, onMounted, ref } from 'vue';
import * as api from '../../api';
import { restartApp } from '../../platform';
import DataLocationChooser from '../DataLocationChooser.vue';
import LegacyLibraryImport from './LegacyLibraryImport.vue';
import { askConfirm } from '../../composables/useFeedback';

withDefaults(defineProps<{ show?: boolean }>(), { show: true });

const status = ref<api.DataLocationStatus | null>(null);
// 由启动器指定的目录不接受迁移。只有可用的选择器才能进入确认流程。
const canMove = computed(() => {
  const value = status.value;
  return !!value?.managed && value.platform !== 'android' && value.drives.length > 0;
});
const editing = ref(false);
const busy = ref(false);
const msg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

async function load(): Promise<void> {
  try {
    status.value = await api.getDataLocation();
    if (!canMove.value) editing.value = false;
    msg.value = null;
  } catch (e) {
    msg.value = { kind: 'err', text: `读取数据位置失败:${(e as Error).message}` };
  }
}

onMounted(load);

async function choose(target: string): Promise<void> {
  if (busy.value || !canMove.value) return;
  const hasData = !!status.value?.legacy_data || !!status.value?.root;
  if (
    hasData &&
    !(await askConfirm({
      title: '迁移数据目录',
      message: '将把现有数据复制到新位置（原目录保留），之后需要重启 MoriTavern。确定继续？',
      confirmText: '继续迁移',
    }))
  ) {
    return;
  }
  busy.value = true;
  msg.value = null;
  try {
    const result = await api.selectDataLocation(target);
    msg.value = {
      kind: 'ok',
      text: result.migrated
        ? `已保存并迁移到 ${result.root},正在重启…`
        : `已保存数据位置 ${result.root},正在重启…`,
    };
    editing.value = false;
    const restarted = await restartApp();
    if (!restarted) {
      msg.value = { kind: 'ok', text: `已保存到 ${result.root}；请关闭并重新启动 MoriTavern 以生效` };
    }
  } catch (e) {
    msg.value = { kind: 'err', text: (e as Error).message };
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div v-show="show" class="sv-field local-storage">
    <h3>存储位置</h3>
    <DataLocationChooser v-if="status?.platform === 'android'" :status="status" />
    <LegacyLibraryImport />
    <details v-if="status">
      <summary>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <rect x="2" y="4" width="20" height="13" rx="2" /><path d="M12 17v4m-5 0h10" />
        </svg>
        <span>
          <b>{{ status.platform === 'android' ? '这台设备' : '这台电脑' }}</b>
          <small>{{ status.platform === 'android' || status.managed ? '查看数据目录' : '由本机启动器管理，展开查看目录' }}</small>
        </span>
        <svg class="caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m5 9 7 7 7-7" /></svg>
      </summary>
      <dl>
        <template v-if="status.root"><dt>数据目录</dt><dd>{{ status.root }}</dd></template>
        <dt>系统数据</dt><dd>{{ status.data_dir }}</dd>
        <dt>生成图片</dt><dd>{{ status.images_dir }}</dd>
        <dt>导入文件</dt><dd>{{ status.imports_dir }}</dd>
      </dl>
      <template v-if="canMove">
        <button type="button" class="sv-btn ghost" :disabled="busy" @click="editing = !editing">
          {{ editing ? '取消' : '更改位置' }}
        </button>
        <p class="sv-note">更改位置会复制现有数据，保留原目录。迁移完成后需要重启森屿。</p>
        <DataLocationChooser v-if="editing" :status="status" :busy="busy" @choose="choose" />
      </template>
    </details>
    <p v-else-if="!msg" role="status" class="sv-note">正在读取存储位置…</p>
    <p v-if="msg" class="sv-feedback" :class="msg.kind === 'err' ? 'err' : 'ok'" role="status">{{ msg.text }}</p>
    <button v-if="!status && msg" type="button" class="sv-btn ghost" @click="load">重新读取</button>
  </div>
</template>

<style scoped>
.local-storage h3 { margin: 0 0 4px; color: var(--sv-pink-deep); font-size: 13px; font-weight: 600; }
summary { cursor: pointer; list-style: none; display: flex; gap: 15px; align-items: center; min-height: 80px; }
summary::-webkit-details-marker { display: none; }
summary span { flex: 1; min-width: 0; }
summary b { color: var(--sv-ink); font-size: 16px; font-weight: 600; }
summary small { display: block; margin-top: 3px; color: var(--sv-ink-dim); font-size: 13px; line-height: 1.6; }
summary svg { flex: none; width: 21px; height: 21px; stroke: var(--sv-pink-deep); fill: none; stroke-width: 1.7; stroke-linecap: round; }
summary .caret { width: 17px; stroke: var(--sv-ink-dim); }
details[open] .caret { transform: rotate(180deg); }
dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 12px 18px; margin: 0 0 16px; font-size: 13px; }
dt { color: var(--sv-ink-dim); }
dd { margin: 0; overflow-wrap: anywhere; }
</style>
