<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import { isTauri } from '@tauri-apps/api/core';
import { isAndroid } from '../../platform';
import { authorizedFetch, BASE, request } from '../../api/client';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import { downloadBlob, saveBinaryFile } from '../../exportFile';
import { useAppStore } from '../../store';

type Mode = 'create' | 'restore' | 'auto' | 'stop' | '';
type Saved = { name: string; created: number; bytes: number };
type RestoreMode = 'inline' | 'new_root';
type Status = {
  supported: boolean;
  manual_export_supported?: boolean;
  restore_supported?: boolean;
  restore_mode?: RestoreMode;
  auto_supported?: boolean;
  manual_export_reason?: string;
  restore_reason?: string;
  auto_reason?: string;
  native_download?: boolean;
  external_dirs?: boolean;
  includes_external_dirs?: boolean;
  enabled?: boolean;
  items?: Saved[];
  failed?: boolean;
  auto_failed?: boolean;
};

function checkedStatus(result: Status): Status {
  if (typeof result?.supported !== 'boolean' ||
    (result.restore_supported && result.restore_mode !== undefined &&
      result.restore_mode !== 'inline' && result.restore_mode !== 'new_root') ||
    [result.manual_export_supported, result.restore_supported, result.auto_supported, result.native_download,
      result.includes_external_dirs, result.external_dirs, result.enabled, result.failed, result.auto_failed]
      .some(v => v !== undefined && typeof v !== 'boolean') ||
    [result.manual_export_reason, result.restore_reason, result.auto_reason]
      .some(v => v !== undefined && typeof v !== 'string') ||
    (result.items !== undefined && (!Array.isArray(result.items) ||
      result.items.some(item => !item || typeof item.name !== 'string' ||
        !Number.isFinite(item.created) || !Number.isFinite(item.bytes))))) {
    throw new Error('未能核实备份服务状态。');
  }
  return result;
}
type Preview = {
  preview: string; restart: boolean; restore_mode?: RestoreMode;
  report: { created: number; characters: number; sessions: number; messages: number; files: number };
};
const props = withDefaults(defineProps<{ show?: boolean; rescue?: boolean }>(), { show: true });
const emit = defineEmits<{ close: []; saving: [active: boolean] }>();
const store = useAppStore();
let disposed = false;
onBeforeUnmount(() => { disposed = true; });
const state = ref<Status>();
const mode = ref<Mode>('');
const pass = ref('');
const again = ref('');
const selected = shallowRef<File>();
const preview = ref<Preview>();
const busy = ref(false);
const notice = ref('');
const failed = ref(false);
const native = computed(() => state.value?.native_download === true);
const desktop = computed(() => !native.value && isTauri());
const canCreate = computed(() => !!state.value && (state.value.manual_export_supported ?? state.value.supported));
const canRestore = computed(() => !!state.value &&
  (state.value.restore_supported ?? (state.value.supported && !native.value)));
const canAuto = computed(() => !!state.value &&
  (state.value.auto_supported ?? (state.value.supported && !native.value)));
const manualOnly = computed(() => canCreate.value && !canRestore.value && !canAuto.value);
const checking = ref(false);
let statusRevision = 0;
function allows(action: Mode) {
  if (action === 'create') return canCreate.value;
  if (action === 'restore') return canRestore.value;
  return (action === 'auto' || action === 'stop') && canAuto.value;
}
const restoreMode = computed<RestoreMode>(() =>
  state.value?.restore_supported === true && state.value.restore_mode === 'new_root' ? 'new_root' : 'inline');
const newRoot = computed(() => restoreMode.value === 'new_root');
const finished = ref<{ mode: RestoreMode; app: boolean }>();
const done = computed(() => !!finished.value);
const trusted = ref(false);
const confirmPass = computed(() => mode.value === 'create' || mode.value === 'auto');
const disabled = computed(() => busy.value || checking.value || store.generating || done.value || !state.value || !props.show);
const ready = computed(() => {
  if (mode.value === 'stop') return true;
  if (Array.from(pass.value.trim()).length < 10 || new TextEncoder().encode(pass.value).length > 512) return false;
  if (mode.value === 'restore') return !!selected.value && (!preview.value || trusted.value);
  return again.value === pass.value;
});
const date = (ts: number) => new Date(ts * 1000).toLocaleString('zh-CN', { hour12: false });
function reset(next: Mode = '') {
  mode.value = next;
  failed.value = false;
  pass.value = again.value = notice.value = '';
  selected.value = preview.value = undefined;
  trusted.value = false;
}
function validSelection(file: File): boolean {
  return /\.mori$/i.test(file.name) && Number.isSafeInteger(file.size) && file.size > 0 && file.size <= 512 * 1024 * 1024;
}
function pick(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  selected.value = undefined;
  preview.value = undefined;
  notice.value = '';
  failed.value = trusted.value = false;
  if (!file) return;
  if (!validSelection(file)) {
    input.value = '';
    failed.value = true;
    notice.value = '请重新选择非空、512 MiB 以内的 .mori 备份。若文件名或大小不可用，请先保存到本机再选择。';
    return;
  }
  selected.value = file;
}
async function refresh() {
  if (busy.value || done.value || !props.show || disposed) return;
  const revision = ++statusRevision;
  checking.value = true;
  notice.value = '';
  failed.value = false;
  try {
    const status = checkedStatus(await request<Status>('/library/status'));
    if (disposed || revision !== statusRevision) return;
    state.value = status;
    if (props.rescue && canCreate.value) reset('create');
  } catch {
    if (disposed || revision !== statusRevision) return;
    state.value = undefined;
    failed.value = true;
    notice.value = '未能读取备份状态，请稍后重试。';
  } finally {
    if (revision === statusRevision) checking.value = false;
  }
}
watch(() => props.show, (show) => {
  if (done.value) return;
  ++statusRevision;
  state.value = undefined;
  checking.value = false;
  reset();
  if (show && typeof window !== 'undefined') void refresh();
}, { immediate: true });
async function send(action: string, body: string | Blob) {
  const response = await authorizedFetch(BASE + '/library/' + action, { method: 'POST', body }, typeof body === 'string');
  if (!response.ok) {
    const error = await response.json().catch(() => null);
    throw new Error(error?.error || '操作未完成，请检查文件大小和本机服务。');
  }
  return response;
}
async function isBackupFile(bytes: Blob) {
  return bytes.size >= 8 && await bytes.slice(0, 8).text() === 'MORILIB1';
}

async function inspect(confirm: boolean) {
  const file = selected.value;
  const revision = statusRevision;
  const expectedMode = restoreMode.value;
  const previous = preview.value;
  const app = desktop.value || native.value;
  if (!file || !validSelection(file) || !await isBackupFile(file)) {
    throw new Error('无法识别备份文件，请重新选择原始 .mori 文件。');
  }
  if (revision !== statusRevision || disposed || !props.show || selected.value !== file || !canRestore.value) return;
  if (confirm && (!previous || !trusted.value || (expectedMode === 'new_root' && previous.restore_mode !== 'new_root'))) {
    throw new Error('恢复方式有变，请重新预览。');
  }
  const meta = new TextEncoder().encode(JSON.stringify({
    pass: pass.value, confirm, preview: previous?.preview, restore_mode: previous?.restore_mode,
  }));
  const length = new DataView(new ArrayBuffer(4));
  length.setUint32(0, meta.byteLength, true);
  const res = await send('restore', new Blob([length.buffer, meta, file], { type: 'application/octet-stream' }));
  const result: Preview | null = await res.json().catch(() => null);
  const matches = expectedMode === 'new_root'
    ? result?.restore_mode === 'new_root'
    : result?.restore_mode === undefined || result.restore_mode === 'inline';
  if (confirm) {
    if (!matches || result?.restart !== true || !previous || result.preview !== previous.preview ||
      result.restore_mode !== previous.restore_mode) {
      throw new Error('未收到匹配的恢复确认，请先核对资料库状态，避免重复操作。');
    }
    finished.value = { mode: expectedMode, app };
    reset();
    return;
  }
  if (revision !== statusRevision || disposed || !props.show || selected.value !== file) return;
  if (!matches) throw new Error('恢复方式与当前资料库不一致，请重新打开本机备份后核对。');
  const report = result?.report;
  if (result?.restart !== false || typeof result.preview !== 'string' || !result.preview.trim() || !report ||
      [report.created, report.files, report.characters, report.sessions, report.messages]
        .some(n => !Number.isSafeInteger(n) || n < 0)) {
    throw new Error('未收到完整的备份预览，请核对备份文件后重试。');
  }
  preview.value = result;
}
// 安卓由本机服务直接保存 .mori，只接收文件回执，避免把整库数据读回网页再上传。
async function saveToDownloads() {
  const res = await send('export', JSON.stringify({ pass: pass.value, destination:'downloads' }));
  const saved = await res.json().catch(() => null);
  if (saved?.ok !== true || typeof saved.location !== 'string' || !saved.location.endsWith('.mori') ||
      typeof saved.file_name !== 'string' || !saved.file_name.endsWith('.mori')) {
    throw new Error('没有收到保存确认，请先检查下载目录，再决定是否重试。');
  }
  reset();
  // 前台只显示行内回执，离开设置后才使用全局提示，避免遮挡按钮。
  if (disposed || !props.show) {
    reportExportSuccess({ saved:true,via:'downloads',fileName:saved.file_name,locationLabel:saved.location },'加密备份已保存');
  } else {
    notice.value = '已保存到 ' + saved.location;
  }
}
async function saveFile(name: string, res: Response) {
  const bytes = await res.blob();
  if (!await isBackupFile(bytes)) {
    throw new Error('未收到可识别的备份文件，请检查本机服务后重试。');
  }
  if (!desktop.value) {
    downloadBlob(name, bytes);
    reset();
    notice.value = '已发起下载。请检查下载目录，另存一份到其他设备。';
    return;
  }
  const result = await saveBinaryFile(name, bytes, '森屿加密备份', ['mori']);
  reset();
  if (!result.saved) {
    notice.value = '已取消保存，未写入备份文件。';
  } else if (disposed || !props.show) {
    reportExportSuccess(result, '加密备份已保存');
  } else {
    notice.value = '已保存到 ' + result.locationLabel;
  }
}

async function act(item?: Saved) {
  if (disabled.value || (item ? !canAuto.value : !allows(mode.value) || !ready.value)) return;
  busy.value = true;
  notice.value = '';
  failed.value = false;
  emit('saving',true);
  try {
    if (native.value && mode.value === 'create') {
      await saveToDownloads();
    } else if (item || mode.value === 'create') {
      const res = item ? await send('download', JSON.stringify({ name: item.name }))
        : await send('export', JSON.stringify({ pass: pass.value }));
      await saveFile(item?.name || '森屿-' + new Date().toISOString().slice(0, 10) + '.mori', res);
    } else if (mode.value === 'restore') {
      await inspect(!!preview.value);
    } else {
      const enabled = mode.value === 'auto';
      const status = checkedStatus(await request<Status>('/library/auto', {
        method: 'POST', body: JSON.stringify(enabled ? { enabled, pass: pass.value } : { enabled }),
      }));
      if (status.enabled !== enabled || (enabled && status.auto_failed)) {
        throw new Error('未能确认自动备份设置，请重新打开本机备份后核对。');
      }
      if (props.show) state.value = status;
      reset();
      notice.value = enabled ? '已保存首份自动备份。' : '已停用自动备份，本机已有文件会保留。';
    }
  } catch (err) {
    preview.value = undefined;
    trusted.value = false;
    failed.value = true;
    notice.value = err instanceof TypeError ? '未收到本机服务的回复，请检查下载目录后重试。'
      : err instanceof Error ? err.message : '操作未完成，请重试。';
  } finally {
    busy.value = false;
    emit('saving',false);
    if (!state.value && props.show && !done.value) void refresh();
  }
}
</script>

<template>
  <section class="library" :class="{ rescue }" aria-label="整库备份与恢复">
    <h3 v-if="!rescue && !mode && !done">{{ manualOnly ? '当前仅支持手动导出' : canRestore ? '备份与恢复' : '本机备份' }}</h3>
    <p v-if="finished" class="success" role="status">
      恢复已就绪，当前资料库已暂停写入。{{ finished.app ? '请完全退出并重启森屿酒馆应用。' : '请重启森屿服务，再刷新页面。' }}
      <template v-if="finished.mode === 'new_root'">重启后切换到新资料库，旧库保留在原路径。</template>
      <template v-else>重启后切换资料，原资料将单独保留。</template>
    </p>
    <template v-else-if="!state">
      <p v-if="checking || busy || !failed" role="status">正在检查备份服务…</p>
      <template v-else>
        <p role="alert">{{ notice }}</p>
        <button type="button" @click="refresh">重试</button>
      </template>
    </template>
    <template v-else>
      <p v-if="!canCreate && (!mode || rescue)">
        {{ state.manual_export_reason || '当前服务或目录布局不支持创建整库备份，请检查本机存储位置及图片和导入目录。' }}
      </p>
      <p v-if="canCreate && (!mode || mode === 'create')">
        将角色、会话和本机设置保存为加密的 .mori 文件。
        <template v-if="state.includes_external_dirs">包含资料根目录下的图片（outputs/images）和导入文件（imports）。</template>
        <template v-else-if="state.external_dirs">不含外置的图片和导入目录，请另行备份这两项。</template>
        <template v-else>包含资料库内的图片和导入文件。</template>
        <template v-if="native">文件会保存到本机下载目录。</template>
      </p>
      <p v-if="!mode && canRestore && newRoot">恢复时会新建资料库，旧库和原路径保留。</p>
      <p v-if="canRestore && state.failed" role="alert">上次恢复未通过检查，已保留原资料。请重新选择完整备份。</p>
      <div v-if="!mode && !rescue && (canCreate || canRestore)" class="actions">
        <button v-if="canCreate" type="button" class="main make-backup" :disabled="disabled" @click="reset('create')">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4" /></svg>
          创建加密备份
        </button>
        <button v-if="canRestore" type="button" class="restore" :disabled="disabled" @click="reset('restore')">从备份恢复</button>
      </div>
      <div v-else-if="mode" class="editor">
        <b v-if="!rescue">{{ ({ create: '创建加密备份', restore: '从备份恢复', auto: '开启自动备份', stop: '关闭自动备份' })[mode] }}</b>
        <p v-if="mode === 'stop'">停止定时保存并移除本机保存的备份口令，已有备份会保留。</p>
        <template v-else>
          <template v-if="mode === 'restore'">
            <p v-if="newRoot">将新建资料库。旧库和原路径保留，旧库的插件不会迁入。</p>
            <p v-else>将整库恢复到当前资料库位置，原资料会单独保留。</p>
            <p>只选择可信的 .mori 文件。不会安装备份中的网页和扩展。角色卡脚本须重新授权。</p>
            <label>选择 .mori 文件<input type="file" :accept="native || isAndroid ? undefined : '.mori'" :disabled="busy" @change="pick" /></label>
          </template>
          <template v-else>
            <p v-if="mode === 'auto'">立即备份一次。此后每隔 24 小时在服务空闲时保存，保留最近 3 份。口令由本机凭据服务加密保存。</p>
            <p>请记好口令，遗忘后无法找回。<template v-if="!rescue">单份最多 512 MiB、5 万个文件，不含浏览器偏好、设备主密钥、日志和历史备份。</template></p>
          </template>
          <label>备份口令<input v-model="pass" type="password" autocomplete="new-password" placeholder="至少 10 个字符" :disabled="busy" @input="preview = undefined; trusted = false" /></label>
          <label v-if="confirmPass">再次输入口令<input v-model="again" autocomplete="new-password" type="password" :disabled="busy" /></label>
          <p v-if="confirmPass && again && pass !== again">两次口令不一致，请重新输入。</p>
          <div v-if="preview" class="review">
            <b>备份预览 · 第 1 版</b>
            <p>{{ date(preview.report.created) }} · {{ preview.report.files }} 个文件</p>
            <p>{{ preview.report.characters }} 个角色 · {{ preview.report.sessions }} 个会话 · {{ preview.report.messages }} 条消息</p>
            <p>确认后暂停写入，重启后整库切换，不合并两边的记录。建议先备份当前资料。</p>
            <label class="trust">
              <input v-model="trusted" type="checkbox" :disabled="busy" />
              {{ newRoot ? '我信任这份备份，同意新建资料库并在重启后切换' : '我信任这份备份，并同意整库切换' }}
            </label>
          </div>
        </template>
        <div class="actions">
          <button type="button" :disabled="busy" @click="rescue ? emit('close') : reset()">取消</button>
          <button type="button" class="main submit-backup" :disabled="disabled || !allows(mode) || !ready" @click="act()">
            {{ busy ? '正在处理…' : mode === 'create' ? (failed ? '重试' : native || desktop ? '加密并保存' : '加密并下载') : mode === 'auto' ? '开启并备份' : mode === 'stop' ? '确认关闭' : preview ? '确认恢复' : '预览备份' }}
          </button>
        </div>
      </div>
      <p v-if="store.generating">请等待当前回复结束。</p>
      <p v-if="notice" :role="failed ? 'alert' : 'status'">{{ notice }}</p>
      <template v-if="!mode && !rescue">
        <p v-if="!canRestore && (canCreate || state.restore_reason)">
          {{ state.restore_reason || '此处不支持原位恢复。' }}
          <template v-if="canCreate && !state.restore_reason?.includes('Linux')">可在支持整库恢复的 Linux 本机资料库中恢复。</template>
        </p>
        <p v-if="!canAuto && (canCreate || state.auto_reason)">{{ state.auto_reason || '此处不支持自动备份。' }}</p>
      </template>
      <template v-if="canCreate && (!mode || mode === 'create')">
        <p v-if="mode === 'create' && native && !canRestore">请在支持整库恢复的 Linux 本机资料库中恢复。</p>
        <p>换设备后，连接密钥可能需要重新填写。恢复后请重新授权需要运行的脚本。</p>
        <p>备份不含程序补丁。恢复时会跳过旧备份中的补丁，重启后使用当前程序内置界面。</p>
      </template>
      <div v-if="!mode && canAuto && !rescue" class="automatic">
        <div><b>自动备份</b><p>每天在本机保存，保留最近 3 份</p></div>
        <button type="button" role="switch" aria-label="自动备份" :aria-checked="!!state?.enabled" class="toggle-auto" :disabled="disabled" @click="reset(state?.enabled ? 'stop' : 'auto')">
          {{ state?.enabled ? '已开启' : '已关闭' }}<span />
        </button>
      </div>
      <p v-if="canAuto && !rescue && state.auto_failed" role="alert">自动备份失败，请检查本机空间和凭据，或重新开启。</p>
      <template v-if="!mode && canAuto && !rescue">
        <button v-for="item in state?.items" :key="item.name" type="button" class="saved" :disabled="disabled" @click="act(item)">
          <span>{{ date(item.created) }} · {{ (item.bytes / 1048576).toFixed(1) }} MiB</span>下载
        </button>
      </template>
    </template>
  </section>
</template>

<style scoped>
.library { padding-bottom: var(--space-4); border-bottom: 1px solid var(--sv-line); overflow-wrap: anywhere; }
h3 { font-size: 21px; font-weight: 650; margin: 0 0 var(--space-2); line-height: 1.5; }
b { font-size: 15px; font-weight: 600; }
p { font-size: 14px; color: var(--sv-ink-soft); line-height: 1.7; margin: var(--space-1) 0; }
[role="status"], [role="alert"] { color: var(--sv-pink-deep); margin: var(--space-3) 0; }
.actions { display: flex; flex-wrap: wrap; gap: var(--space-2); margin: var(--space-4) 0; }
button { font: inherit; font-weight: 600; font-size: 14px; cursor: pointer; color: var(--sv-pink-deep); background: transparent; min-height: 44px; border: 1px solid var(--sv-line); border-radius: 12px; padding: var(--space-2) var(--space-2); }
button:disabled { opacity: .6; cursor: default; }
button:focus-visible, input:focus-visible { outline: 2px solid var(--sv-pink-deep); outline-offset: 2px; }
.actions button { flex: 1 1 118px; }
.actions .main { flex-grow: 1.4; flex-basis: 148px; display: flex; align-items: center; justify-content: center; gap: var(--space-2); background: var(--sv-pink-deep); color: var(--sv-accent-fg); border-color: transparent; }
.main:enabled:hover { filter: brightness(1.07); }
svg { width: 18px; height: 18px; stroke: currentColor; fill: none; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.automatic, .saved, .toggle-auto { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); }
.automatic p { font-size: 13px; margin: var(--space-1) 0 0; }
.toggle-auto, .saved { border: none; padding: 0; font-size: 13px; font-weight: 500; }
.toggle-auto { flex: none; gap: var(--space-1); }
.toggle-auto span { width: 36px; height: 22px; border-radius: 20px; background: var(--sv-ink-dim); display: flex; padding: var(--space-1); box-sizing: border-box; }
.toggle-auto span::after { content: ''; width: 16px; height: 16px; border-radius: 50%; background: var(--sv-accent-fg); }
.toggle-auto[aria-checked="true"] span { background: var(--sv-pink-deep); justify-content: flex-end; }
.saved { width: 100%; text-align: left; }
.saved span { color: var(--sv-ink-soft); font-variant-numeric: tabular-nums; }
.editor, .review { margin-top: var(--space-3); padding-top: var(--space-3); border-top: 1px solid var(--sv-line); }
.editor p, label { font-size: 13px; }
label { display: block; margin-top: var(--space-3); }
label input:not([type="checkbox"]) { display: block; box-sizing: border-box; font: inherit; font-size: 16px; width: 100%; min-width: 0; padding: var(--space-2); margin-top: var(--space-1); border: 1px solid var(--sv-line); background: transparent; color: var(--sv-ink); border-radius: 9px; }
.trust { display: flex; align-items: center; gap: var(--space-2); min-height: 40px; }
.trust input { accent-color: var(--sv-pink-deep); }
.library.rescue { padding-bottom: 10px; border: 0; }
.rescue p { font-size: 13px; line-height: 1.55; }
.rescue .editor { margin: 8px 0; padding: 0; border: none; background: none; }
.rescue .actions { margin: 10px 0 4px; }
.rescue .actions button { flex-basis: 100px; }
.rescue input { font-size: 16px; }
[role="alert"] { color: var(--sv-red, var(--sv-ink)); }
</style>
