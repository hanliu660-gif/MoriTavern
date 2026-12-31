<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import { askConfirm, showToast } from '../../composables/useFeedback';
import { safeModeActive } from '../../composables/useSafeMode';
import { isAndroidTauri } from '../../platform';
import { PLUGINS } from '../../extensions/bootstrap';
import { readArchive } from '../../extensions/binary';
import { capabilityLabels } from '../../extensions/permissions';
import type { Archived } from '../../extensions/management';
import type { PluginHost } from '../../extensions/host';
import type { PluginInfo, PluginKind, PluginSettings } from '../../extensions/contract';
import Icon from '../reader/Icon.vue';
import PluginAccess from './view/PluginAccess.vue';

const bridge = inject(PLUGINS);
const host = shallowRef<PluginHost>();
const library = computed(() => host.value?.library.value);
const problem = ref('');
const picker = ref<HTMLInputElement>();
const doing = ref(false);
const processing = computed(() => !!host.value?.busy.value || !!host.value?.loading.value || doing.value);
const paused = computed(() => !!library.value?.safeMode || safeModeActive.value);
const expanded = ref('');
const draft = ref<PluginSettings>({});
const selected = computed(() => library.value?.items.find(p => p.manifest.id === expanded.value));
const removeData = ref(false);
const search = ref('');
const kinds: Record<PluginKind, string> = { theme: '主题', panel: '面板', story: '剧情', utility: '工具' };
const installed = computed(() => {
  const items = library.value?.items ?? [];
  const query = search.value.trim().toLowerCase();
  if (!query || items.length < 6) return items;
  return items.filter(({ manifest: m }) =>
    [m.name, m.id, m.author, m.description, ...m.types.map(k => kinds[k])].join(' ').toLowerCase().includes(query));
});
let alive = true;
function report(error: unknown) {
  if (alive) problem.value = error instanceof Error ? error.message : '操作未完成，请稍后重试。';
}
async function load() {
  if (doing.value) return;
  problem.value = '';
  doing.value = true;
  try {
    if (!bridge) throw new Error('扩展管理暂时不可用，请重新打开酒馆。');
    if (host.value) await host.value.refresh();
    else host.value = await bridge.ensure();
  } catch (error) { report(error); }
  finally { doing.value = false; }
}
onMounted(() => { void load(); });
onBeforeUnmount(() => { alive = false; });

function failure(item: PluginInfo) {
  return host.value?.failures.get(item.manifest.id) ?? item.lastError;
}
function trace(item: PluginInfo) {
  return host.value?.stats.get(item.manifest.id);
}
const conflicts = ref<string[]>([]);
let baseline: { library: string; id: string; digest: string; values: PluginSettings } | undefined;
function reset() {
  const row = selected.value;
  baseline = row && library.value ? {
    library: library.value.libraryId, id: row.manifest.id, digest: row.digest, values: { ...row.settings },
  } : undefined;
  draft.value = { ...row?.settings };
  conflicts.value = [];
  removeData.value = false;
}
watch(library, lib => {
  if (!lib || !expanded.value) return;
  const row = selected.value;
  if (!row || !baseline || baseline.library !== lib.libraryId || row.manifest.id !== baseline.id) {
    expanded.value = '';
    reset();
    return;
  }
  if (row.digest !== baseline.digest) {
    reset();
    return;
  }
  const next = new Set(conflicts.value);
  for (const [key, value] of Object.entries(row.settings)) {
    const before = baseline.values[key];
    if (draft.value[key] === before) draft.value[key] = value;
    if (draft.value[key] === value) next.delete(key);
    else if (value !== before) next.add(key);
  }
  conflicts.value = [...next];
  baseline.values = { ...row.settings };
  removeData.value = false;
});
function dirty() {
  return !!selected.value && Object.entries(selected.value.settings).some(([k, v]) => draft.value[k] !== v);
}
async function options(item: PluginInfo) {
  if (dirty() && !await askConfirm({ title: '放弃未保存的设置？', message: '关闭后会恢复上次保存的内容。', confirmText: '放弃修改', danger: true })) return;
  expanded.value = expanded.value === item.manifest.id ? '' : item.manifest.id;
  reset();
}
async function manage(task: (service: PluginHost) => Promise<boolean | void>, notice?: string) {
  if (!host.value || processing.value) return;
  doing.value = true;
  problem.value = '';
  try {
    const ok = await task(host.value);
    if (ok && notice) showToast(notice, 'success');
  } catch (error) { report(error); }
  finally { doing.value = false; }
}
function imported(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  const libraryId = library.value?.libraryId;
  void manage(async service => {
    const valid = () => alive && libraryId === service.library.value?.libraryId;
    const archive = await readArchive(file);
    if (!valid()) return false;
    return service.install({ archive }, valid);
  }, '插件已安装，可在列表中查看权限并启用。');
}
function edit(item?: PluginInfo) {
  const libraryId = library.value?.libraryId;
  void manage(async service => {
    const copy = item ? await service.source(item) : undefined;
    const active = () => alive && libraryId === service.library.value?.libraryId &&
      (!item || !!service.library.value?.items.some(p => p.manifest.id === item.manifest.id && p.digest === item.digest));
    if (active()) await bridge?.openEditor(copy, active);
  });
}
function settings(item: PluginInfo) {
  const values = { ...draft.value };
  void manage(async service => {
    const changed = conflicts.value.filter(key => item.settings[key] !== values[key]);
    if (changed.length && !await askConfirm({
      title: '部分设置已在别处修改',
      message: '以下设置有冲突，是否使用当前输入覆盖它们？\n' + changed.map(key => item.manifest.settings[key].label).join('、'),
      confirmText: '使用当前输入', danger: true,
    })) return false;
    if (!alive || selected.value?.revision !== item.revision) return false;
    return service.saveSettings(item, values);
  }, '插件设置已保存。');
}
function uninstall(item: PluginInfo | Archived, purge: boolean) {
  void manage(service => service.uninstall(item, purge), purge ? '插件数据已移除。' : '插件已卸载，独立数据已保留。');
}
</script>

<template>
  <section class="mori-extensions" aria-label="扩展管理" :aria-busy="processing">
    <header class="ext-head">
      <div class="ext-heading">
        <h3>已安装插件</h3>
        <span v-if="library">{{ library.items.filter(p => p.enabled).length }} / {{ library.items.length }} 已启用</span>
      </div>
      <div class="ext-actions">
        <input ref="picker" type="file" hidden :accept="isAndroidTauri ? undefined : '.moriplugin'" @change="imported">
        <button type="button" :disabled="processing || !library" @click="picker?.click()"><Icon name="file-up" />导入插件</button>
        <button type="button" class="primary" data-studio :disabled="processing || !library" @click="edit()"><Icon name="pen-line" />制作插件</button>
      </div>
    </header>
    <p v-if="problem || host?.error.value" role="alert" class="ext-issue">
      {{ problem || host?.error.value }}
      <button type="button" :disabled="processing" @click="load">重新读取</button>
    </p>
    <p v-else-if="!library" class="ext-note" role="status">正在读取插件列表…</p>
    <template v-if="library && host">
      <div v-if="paused" class="ext-issue" role="status">
        {{ safeModeActive ? '酒馆安全模式已暂停所有插件。' : '插件安全模式已开启。退出后可逐个启用插件。' }}
      </div>
      <input v-if="library.items.length >= 6" v-model="search" class="ext-search" type="search" placeholder="搜索名称、作者或类型" aria-label="搜索插件">
      <div v-if="!library.items.length" class="ext-empty">
        <Icon name="package-open" :size="35" />
        <strong>目前没有已安装的酒馆插件</strong>
        <p>导入 .moriplugin 文件，或从“制作插件”里的主题和剧情示例开始。</p>
      </div>
      <p v-else-if="!installed.length" role="status">没有匹配的插件。</p>
      <article v-for="item in installed" :key="item.manifest.id" class="ext-row">
        <div class="ext-main">
          <div class="ext-glyph"><Icon :name="item.manifest.types.includes('theme') ? 'palette' : 'puzzle'" :size="23" /></div>
          <div class="ext-info">
            <h4>{{ item.manifest.name }}</h4>
            <span>{{ item.manifest.version }} · {{ item.manifest.author }} · {{ item.manifest.types.map(k => kinds[k]).join('、') }}</span>
          </div>
          <button
type="button" :aria-label="(item.enabled ? '停用' : '启用') + item.manifest.name"
            :disabled="processing || (!item.enabled && paused)" :class="{ primary: !item.enabled }"
            @click="manage(service => item.enabled ? service.disable(item) : service.enable(item))">
            {{ item.enabled ? '停用' : '启用' }}
          </button>
        </div>
        <p v-if="item.manifest.description" class="ext-desc">{{ item.manifest.description }}</p>
        <div v-if="failure(item)" class="ext-issue">
          {{ failure(item) }}
          <button v-if="item.enabled && !paused" type="button" :disabled="processing" @click="manage(service => service.refresh(item.manifest.id))">重试运行</button>
        </div>
        <PluginAccess v-if="item.enabled && !paused" :id="item.manifest.id" />
        <button
type="button" class="ext-expand" data-configure :aria-expanded="expanded === item.manifest.id"
          :disabled="processing" @click="options(item)">
          <Icon name="settings" :size="17" />设置与权限
          <Icon name="chevron-down" :size="16" />
        </button>
        <div v-if="expanded === item.manifest.id" class="ext-detail">
          <p class="ext-note">{{ item.manifest.id }} · 最低宿主版本 {{ item.manifest.minHostVersion }}</p>
          <ul v-if="item.manifest.permissions.length" aria-label="声明的权限">
            <li v-for="cap in item.manifest.permissions" :key="cap">{{ capabilityLabels[cap] }}</li>
          </ul>
          <p v-else>仅使用基础生命周期。</p>
          <form v-if="Object.keys(item.manifest.settings).length" @submit.prevent="settings(item)">
            <label v-for="(spec, key) in item.manifest.settings" :key="key">
              <span>{{ spec.label }}</span>
              <input v-if="spec.type === 'boolean'" v-model="draft[key]" :disabled="processing" type="checkbox">
              <input
v-else-if="spec.type === 'number'" v-model.number="draft[key]" :disabled="processing" type="number"
                required :min="spec.min" :max="spec.max" step="any">
              <select v-else-if="spec.type === 'select'" v-model="draft[key]" :disabled="processing">
                <option v-for="option in spec.options" :key="option" :value="option">{{ option }}</option>
              </select>
              <input v-else v-model="draft[key]" :disabled="processing" type="text" maxlength="2048">
            </label>
            <div class="ext-actions">
              <button type="submit" class="primary" :disabled="processing || !dirty()">保存设置</button>
              <button type="button" data-reset :disabled="processing || !dirty()" @click="reset">取消修改</button>
            </div>
          </form>
          <details v-if="trace(item)" class="ext-debug">
            <summary>最近运行 {{ trace(item)?.elapsedMs }} ms</summary>
            <p v-for="(line, index) in trace(item)?.logs" :key="index">{{ line.level }} · {{ line.text }}</p>
          </details>
          <div class="ext-actions">
            <button type="button" :disabled="processing" @click="edit(item)">编辑副本</button>
            <button type="button" :disabled="processing" @click="manage(service => service.exportData(item))">导出数据</button>
            <button v-if="item.previous" type="button" :disabled="processing" @click="manage(service => service.rollback(item), '已回退，请重新启用。')">
              回退到 {{ item.previous.version }}
            </button>
          </div>
          <div class="ext-delete">
            <label><input v-model="removeData" type="checkbox" :disabled="processing"> 同时删除独立数据</label>
            <button type="button" :disabled="processing" @click="uninstall(item, removeData)">卸载插件</button>
          </div>
        </div>
      </article>
      <details v-if="library.retained.length" class="ext-archive">
        <summary>已卸载插件的保留数据（{{ library.retained.length }}）</summary>
        <div v-for="entry in library.retained" :key="entry.id" class="ext-delete">
          <span>{{ entry.id }}</span>
          <div class="ext-actions">
            <button type="button" :disabled="processing" @click="manage(service => service.exportData(entry))">导出</button>
            <button type="button" :disabled="processing" @click="uninstall(entry, true)">删除</button>
          </div>
        </div>
      </details>
      <footer>
        <button type="button" :disabled="processing || safeModeActive" @click="manage(service => service.toggleSafeMode())">
          <Icon name="shield-check" />{{ library.safeMode ? '退出插件安全模式' : '插件安全模式' }}
        </button>
        <button type="button" :disabled="processing" @click="load"><Icon name="refresh-cw" :size="16" />刷新</button>
      </footer>
    </template>
  </section>
</template>

<style scoped src="./extensionManager.css"></style>
