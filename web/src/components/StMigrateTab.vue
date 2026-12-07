<script setup lang="ts">
// SillyTavern 一键扫描与迁入页签（本机目录自动探测 / 手动路径 / 官方备份 ZIP）。
// 只读扫描源目录，绝不读取 secrets.json，跳过 backups/ 与 thumbnails/。
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { isAndroid, requestAllFilesAccess } from '../platform';
import * as api from '../api';
import { getDataLocation } from '../api/dataLocation';
import type {
  DetectedStInstall,
  MigrateCategoryReceipt,
  StMigrateOptions,
  StMigrateReport,
  StScanReport,
  ZipUploadProgress,
} from '../api';

const props = defineProps<{
  initialZip?: File | null;
}>();

const store = useAppStore();

const sourceMode = ref<'local' | 'zip'>(props.initialZip ? 'zip' : 'local');
const detecting = ref(false);
const androidNeedsStoragePerm = ref(false);
const installs = ref<DetectedStInstall[]>([]);
const manualPath = ref('');
const selectedUser = ref('');
const zipFile = ref<File | null>(null);
const zipInput = ref<HTMLInputElement | null>(null);
const zipDragging = ref(false);
const uploadedZipId = ref<string | null>(null);
const uploadProgress = ref<ZipUploadProgress | null>(null);
const uploadStage = ref<'idle' | 'uploading' | 'scanning'>('idle');
let uploadAbort: AbortController | null = null;

const scanning = ref(false);
const importing = ref(false);
const scan = ref<StScanReport | null>(null);
const report = ref<StMigrateReport | null>(null);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const options = reactive<StMigrateOptions>({
  characters: true,
  chats: true,
  worldbooks: true,
  presets: true,
  regex_scripts: true,
  quick_replies: true,
  personas: true,
  conflict: 'skip',
});

interface CategoryCardDef {
  key: 'characters' | 'chats' | 'worldbooks' | 'presets' | 'regex_scripts' | 'quick_replies' | 'personas';
  label: string;
  desc: string;
}

const CATEGORIES: readonly CategoryCardDef[] = [
  { key: 'characters', label: '角色卡', desc: 'PNG / CHARX / JSON，含内嵌世界书与头像' },
  { key: 'worldbooks', label: '世界书', desc: '还原 charLore 角色绑定与全局启用状态' },
  { key: 'chats', label: '聊天记录', desc: '.jsonl 无损保留 swipes、swipe_id 与扩展元数据' },
  { key: 'presets', label: 'ST 原生预设', desc: '仅 Chat Completion，保留 12 锚点与采样参数' },
  { key: 'regex_scripts', label: '全局正则', desc: 'settings.json 内的显示层与提示词正则' },
  { key: 'quick_replies', label: '快速回复 QR', desc: 'QuickReplies v2 快捷词与开关状态' },
  { key: 'personas', label: '人设面具', desc: 'Persona 设定及角色专属锁定关系' },
];

const selectedCount = computed(() => {
  if (!scan.value) return 0;
  let total = 0;
  for (const c of CATEGORIES) {
    if (options[c.key]) total += scan.value[c.key].count;
  }
  return total;
});

async function refreshAndroidStoragePerm(): Promise<void> {
  if (!isAndroid) return;
  try {
    const dl = await getDataLocation();
    androidNeedsStoragePerm.value = Boolean(dl.needs_permission);
  } catch {
    /* 忽略 */
  }
}

async function grantAndroidStorageAndDetect(): Promise<void> {
  await requestAllFilesAccess();
  // 留给系统设置返回后点重新探测的清晰反馈
  feedback.value = {
    kind: 'ok',
    text: '请在系统页面开启「允许管理所有文件」，返回后点击「重新探测」即可自动扫描 TT / ST / SD 目录。',
  };
}

async function runDetect(): Promise<void> {
  detecting.value = true;
  feedback.value = null;
  try {
    await refreshAndroidStoragePerm();
    installs.value = await api.detectLocalStInstalls();
    if (installs.value.length > 0 && !manualPath.value) {
      manualPath.value = installs.value[0].root_path;
      selectedUser.value = installs.value[0].default_user;
    }
  } catch (e) {
    feedback.value = { kind: 'err', text: `自动探测失败：${(e as Error).message}` };
  } finally {
    detecting.value = false;
  }
}

function pickInstall(inst: DetectedStInstall): void {
  manualPath.value = inst.root_path;
  selectedUser.value = inst.default_user;
  void runLocalScan();
}

async function runLocalScan(): Promise<void> {
  const path = manualPath.value.trim();
  if (!path || scanning.value) return;
  scanning.value = true;
  feedback.value = null;
  report.value = null;
  try {
    const res = await api.scanLocalSt(path, selectedUser.value || undefined);
    scan.value = res;
    selectedUser.value = res.active_user;
  } catch (e) {
    scan.value = null;
    feedback.value = { kind: 'err', text: `扫描失败：${(e as Error).message}` };
  } finally {
    scanning.value = false;
  }
}

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}

function releaseUploadedZip(): void {
  if (uploadAbort) {
    uploadAbort.abort();
    uploadAbort = null;
  }
  const id = uploadedZipId.value;
  uploadedZipId.value = null;
  if (id) void api.cleanupUploadedStZip(id);
}

async function handleZipFile(file: File): Promise<void> {
  releaseUploadedZip();
  zipFile.value = file;
  scanning.value = true;
  uploadStage.value = 'uploading';
  uploadProgress.value = { uploaded: 0, total: file.size, percent: 0 };
  feedback.value = null;
  report.value = null;
  scan.value = null;
  const controller = new AbortController();
  uploadAbort = controller;
  try {
    const id = await api.uploadStBackupZipChunked(
      file,
      (p) => {
        uploadProgress.value = p;
      },
      controller.signal,
    );
    uploadedZipId.value = id;
    uploadStage.value = 'scanning';
    scan.value = await api.scanUploadedStZip(id, file.name);
  } catch (e) {
    if ((e as Error)?.name === 'AbortError') return;
    scan.value = null;
    releaseUploadedZip();
    feedback.value = { kind: 'err', text: `ZIP 扫描失败：${(e as Error).message}` };
  } finally {
    if (uploadAbort === controller) uploadAbort = null;
    scanning.value = false;
    uploadStage.value = 'idle';
  }
}

function onZipPicked(e: Event): void {
  const input = e.target as HTMLInputElement;
  const f = input.files?.[0];
  input.value = '';
  if (f) void handleZipFile(f);
}

function onZipDrop(e: DragEvent): void {
  zipDragging.value = false;
  const f = e.dataTransfer?.files?.[0];
  if (f) void handleZipFile(f);
}

async function refreshStoresAfterImport(res: StMigrateReport): Promise<void> {
  const tasks: Promise<unknown>[] = [];
  if (res.characters.imported > 0) tasks.push(store.loadCharacters(false));
  if (res.worldbooks.imported > 0) tasks.push(store.loadWorldBooks());
  if (res.presets.imported > 0) tasks.push(store.loadPromptInject());
  if (res.regex_scripts.imported > 0) tasks.push(store.loadRegexScripts());
  if (res.quick_replies.imported > 0) tasks.push(store.loadQuickReplies());
  if (res.chats.imported > 0 && store.currentCharacterId) {
    tasks.push(store.loadSessions(store.currentCharacterId));
  }
  await Promise.allSettled(tasks);
}

async function runImport(): Promise<void> {
  if (!scan.value || importing.value) return;
  importing.value = true;
  feedback.value = null;
  report.value = null;
  try {
    const payload: StMigrateOptions = { ...options };
    let res: StMigrateReport;
    if (sourceMode.value === 'zip' && zipFile.value) {
      let id = uploadedZipId.value;
      if (!id) {
        uploadStage.value = 'uploading';
        uploadProgress.value = { uploaded: 0, total: zipFile.value.size, percent: 0 };
        id = await api.uploadStBackupZipChunked(zipFile.value, (p) => {
          uploadProgress.value = p;
        });
        uploadedZipId.value = id;
        uploadStage.value = 'idle';
      }
      res = await api.importUploadedStZip(id, zipFile.value.name, payload);
      // 后端迁入完成后已自动删除临时 ZIP 释放存储空间
      uploadedZipId.value = null;
    } else {
      res = await api.importLocalSt(manualPath.value.trim(), payload, selectedUser.value || undefined);
    }
    report.value = res;
    await refreshStoresAfterImport(res);
    const totalImported = CATEGORIES.reduce((sum, c) => sum + res[c.key].imported, 0);
    const totalFailed = CATEGORIES.reduce((sum, c) => sum + res[c.key].failed, 0);
    feedback.value =
      totalFailed > 0
        ? { kind: 'err', text: `迁入完成：成功 ${totalImported} 项，失败 ${totalFailed} 项，详见下方回执。` }
        : { kind: 'ok', text: `迁入完成：已导入 ${totalImported} 项 SillyTavern 资产，源目录零改动。` };
  } catch (e) {
    feedback.value = { kind: 'err', text: `迁入失败：${(e as Error).message}` };
  } finally {
    importing.value = false;
    uploadStage.value = 'idle';
  }
}

function receiptLine(r: MigrateCategoryReceipt): string {
  const parts = [`导入 ${r.imported}`];
  if (r.skipped > 0) parts.push(`跳过 ${r.skipped}`);
  if (r.failed > 0) parts.push(`失败 ${r.failed}`);
  return parts.join(' · ');
}

onMounted(() => {
  if (props.initialZip) {
    sourceMode.value = 'zip';
    void handleZipFile(props.initialZip);
    return;
  }
  void runDetect();
});

onBeforeUnmount(() => {
  releaseUploadedZip();
});

watch(
  () => props.initialZip,
  (f) => {
    if (f && f !== zipFile.value) {
      sourceMode.value = 'zip';
      void handleZipFile(f);
    }
  },
);
</script>

<template>
  <div class="stm-root">
    <!-- 安全承诺与来源切换 -->
    <div class="stm-banner">
      <div class="stm-pill-bar">
        <button
          type="button"
          class="stm-pill"
          :class="{ active: sourceMode === 'local' }"
          @click="sourceMode = 'local'"
        >
          本机目录
        </button>
        <button
          type="button"
          class="stm-pill"
          :class="{ active: sourceMode === 'zip' }"
          @click="sourceMode = 'zip'"
        >
          备份 ZIP
        </button>
      </div>
      <span class="stm-safe-badge">只读扫描 · 跳过密钥文件</span>
    </div>

    <!-- 来源 A：本机目录 -->
    <div v-if="sourceMode === 'local'" class="stm-card">
      <div class="stm-card-head">
        <b>探测本机酒馆数据目录</b>
        <button type="button" class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap" :disabled="detecting" @click="runDetect">
          {{ detecting ? '探测中…' : '重新探测' }}
        </button>
      </div>

      <div v-if="isAndroid && androidNeedsStoragePerm" class="stm-perm-bar">
        <span class="sv-note stm-zero-margin">
          尚未开启「所有文件访问」权限，无法直接扫描手机中的 TT / SillyDroid / ST 目录或 Download 大备份包。
        </span>
        <button
          type="button"
          class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
          @click="grantAndroidStorageAndDetect"
        >
          授权所有文件访问
        </button>
      </div>

      <div v-if="installs.length > 0" class="stm-detected-list">
        <button
          v-for="inst in installs"
          :key="inst.root_path"
          type="button"
          class="stm-detected-item"
          :class="{ active: manualPath === inst.root_path }"
          @click="pickInstall(inst)"
        >
          <span class="stm-detected-path">{{ inst.root_path.replace(/^\\\\\?\\/, '') }}</span>
          <span class="stm-detected-meta">
            {{ inst.layout === 'backup-zip' ? '本地备份 ZIP · 零拷贝直读' : `用户：${inst.users.join('、')}` }}
          </span>
        </button>
      </div>
      <div v-else-if="isAndroid" class="stm-perm-bar">
        <span class="sv-note stm-zero-margin">
          <b>安卓系统隔离说明：</b>Android 11+ 禁止应用直接读取 TauriTavern（TT）私有安装目录（即使开启所有文件权限也不允许越权访问其他 App 私有区）。<br />
          请先在 <b>TT → 设置 → 导出数据</b>生成 <code>tauritavern-data-*.zip</code> 到手机下载目录，再点「重新探测」或直接点右侧按钮选择该备份包一键迁入。
        </span>
        <button
          type="button"
          class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
          @click="sourceMode = 'zip'"
        >
          选择 TT 备份 ZIP →
        </button>
      </div>
      <p v-else class="sv-note stm-zero-margin">
        未自动探测到常见目录；可手动粘贴酒馆数据根目录、用户目录或本机 .zip 备份包完整路径（免拷贝零内存直读）。
      </p>

      <div class="stm-path-row">
        <input
          v-model="manualPath"
          type="text"
          class="sv-input stm-path-input"
          placeholder="粘贴酒馆目录或本机 .zip 备份包完整路径"
          @keydown.enter="runLocalScan"
        />
        <button
          type="button"
          class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
          :disabled="scanning || !manualPath.trim()"
          @click="runLocalScan"
        >
          {{ scanning ? '扫描中…' : '只读扫描' }}
        </button>
      </div>

      <div v-if="scan && scan.users.length > 1" class="sv-inp-row">
        <label class="sv-inp-tag">切换酒馆账号</label>
        <select v-model="selectedUser" class="sv-select" @change="runLocalScan">
          <option v-for="u in scan.users" :key="u" :value="u">{{ u }}</option>
        </select>
      </div>
    </div>

    <!-- 来源 B：备份 ZIP -->
    <div v-else class="stm-card">
      <div
        class="stm-dropzone"
        :class="{ dragging: zipDragging }"
        @dragover.prevent="zipDragging = true"
        @dragleave.prevent="zipDragging = false"
        @drop.prevent="onZipDrop"
        @click="zipInput?.click()"
      >
        <b class="stm-drop-title">
          {{ zipFile ? `${zipFile.name}（${formatSize(zipFile.size)}）` : '选择或拖拽酒馆生态备份 ZIP' }}
        </b>
        <span class="sv-note stm-zero-margin">
          兼容 SillyDroid / SillyTavern / TauriTavern 备份包（8MB 分片流式落盘 + 按需索引，支持 2GB–10GB 超大包不闪退，自动跳过密钥与冗余备份）。
        </span>
        <div v-if="uploadStage !== 'idle' && uploadProgress" class="stm-progress-box">
          <div class="stm-progress-head">
            <span>
              {{
                uploadStage === 'uploading'
                  ? `分片流式读取中：${formatSize(uploadProgress.uploaded)} / ${formatSize(uploadProgress.total)}`
                  : '正在按需索引 ZIP 目录结构（低内存模式）…'
              }}
            </span>
            <b>{{ uploadStage === 'uploading' ? `${uploadProgress.percent}%` : '索引中' }}</b>
          </div>
          <div class="stm-progress-track">
            <div
              class="stm-progress-fill"
              :style="{ width: `${uploadStage === 'uploading' ? uploadProgress.percent : 100}%` }"
            />
          </div>
        </div>
        <button type="button" class="sv-btn primary sv-btn-sm" :disabled="scanning || importing">
          {{
            uploadStage === 'uploading'
              ? `读取分片 ${uploadProgress?.percent ?? 0}%…`
              : scanning
                ? '正在索引预览…'
                : zipFile
                  ? '更换 ZIP 文件'
                  : '选择备份 ZIP'
          }}
        </button>
      </div>
      <input
        ref="zipInput"
        type="file"
        :accept="isAndroid ? undefined : '.zip,application/zip,application/x-zip-compressed'"
        class="hidden"
        @change="onZipPicked"
      />
    </div>

    <!-- 扫描预览清单 -->
    <template v-if="scan">
      <div class="stm-scan-meta">
        <span>已解析目录：{{ scan.resolved_user_dir }}</span>
        <div class="stm-conflict-row">
          <label class="sv-note stm-zero-margin">同名冲突：</label>
          <select v-model="options.conflict" class="sv-select sm">
            <option value="skip">跳过同名项（推荐，防重复）</option>
            <option value="copy">保留为新副本</option>
          </select>
        </div>
      </div>

      <div class="stm-grid">
        <label
          v-for="cat in CATEGORIES"
          :key="cat.key"
          class="stm-cat"
          :class="{ checked: options[cat.key], empty: scan[cat.key].count === 0 }"
        >
          <div class="stm-cat-top">
            <input v-model="options[cat.key]" type="checkbox" :disabled="scan[cat.key].count === 0" />
            <b>{{ cat.label }}</b>
            <span class="stm-cat-count">{{ scan[cat.key].count }} 项</span>
          </div>
          <span class="stm-cat-desc">{{ cat.desc }}</span>
          <span v-if="scan[cat.key].conflicts > 0" class="stm-cat-warn">
            {{ scan[cat.key].conflicts }} 项与现有名称重复
          </span>
          <span v-else-if="scan[cat.key].items.length > 0" class="stm-cat-preview">
            {{ scan[cat.key].items.slice(0, 3).join('、') }}{{ scan[cat.key].count > 3 ? '…' : '' }}
          </span>
        </label>
      </div>

      <div v-if="scan.warnings.length > 0 || scan.unmatched_chats.length > 0" class="stm-warnings">
        <p v-for="(w, i) in scan.warnings" :key="`w-${i}`" class="sv-note stm-zero-margin">· {{ w }}</p>
        <p v-if="scan.unmatched_chats.length > 0" class="sv-note stm-zero-margin">
          · 有 {{ scan.unmatched_chats.length }} 份聊天记录未匹配到角色卡，将在迁入时安全跳过。
        </p>
      </div>

      <div class="stm-sticky-bar">
        <span class="sv-note stm-zero-margin">
          已选 {{ selectedCount }} 项资产，按依赖顺序（角色卡 → 世界书 → 聊天 → 预设/正则/QR/人设）安全落库
        </span>
        <button
          type="button"
          class="sv-btn primary"
          :disabled="importing || selectedCount === 0"
          @click="runImport"
        >
          {{ importing ? '正在迁入…' : `一键迁入（${selectedCount} 项）` }}
        </button>
      </div>
    </template>

    <div v-if="feedback" class="sv-feedback" :class="feedback.kind === 'err' ? 'err' : 'ok'">
      {{ feedback.text }}
    </div>

    <!-- 迁入回执 -->
    <div v-if="report" class="stm-receipt">
      <div class="sv-field-label"><span class="sv-supreme yellow" /> 迁入回执</div>
      <div v-for="cat in CATEGORIES" :key="`rec-${cat.key}`" class="stm-receipt-row">
        <b>{{ cat.label }}</b>
        <span>{{ receiptLine(report[cat.key]) }}</span>
      </div>
      <p v-for="(w, i) in report.warnings" :key="`rw-${i}`" class="sv-note stm-zero-margin">
        · {{ w }}
      </p>
    </div>
  </div>
</template>

<style scoped>
.stm-root { display: flex; flex-direction: column; gap: var(--space-3); }
.stm-banner { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); }
.stm-pill-bar { display: inline-flex; padding: 3px; border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-surface); gap: 4px; }
.stm-pill { border: 0; background: transparent; padding: 5px 12px; border-radius: calc(var(--radius) - 2px); font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink-soft); cursor: pointer; white-space: nowrap; transition: background var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out); }
.stm-pill.active { background: var(--sv-pink-deep); color: var(--sv-accent-fg); }
.stm-safe-badge { font-size: var(--text-2xs); font-weight: 700; padding: 3px 9px; border-radius: 999px; border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface); color: var(--sv-ink-dim); white-space: nowrap; }
.stm-card { border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); padding: var(--space-3); background: var(--sv-surface-elevated); display: flex; flex-direction: column; gap: var(--space-2-5); }
.stm-card-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); font-size: var(--text-sm); color: var(--sv-ink); }
.stm-detected-list { display: flex; flex-direction: column; gap: var(--space-1-5); }
.stm-perm-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-2) var(--space-2-5); border: var(--bw-thin) dashed var(--sv-pink-deep); border-radius: var(--radius); background: var(--sv-pink-light); }
.stm-detected-item { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-2) var(--space-2-5); border: var(--bw-thin) solid var(--sv-line); border-radius: var(--radius); background: var(--sv-surface); color: var(--sv-ink); cursor: pointer; text-align: left; }
.stm-detected-item.active { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.stm-detected-path { font-size: var(--text-xs); font-weight: 600; word-break: break-all; }
.stm-detected-meta { font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.stm-path-row { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center; }
.stm-path-input { flex: 1 1 200px; min-width: 0; }
.stm-dropzone { border: var(--bw-thin) dashed var(--sv-line-strong); border-radius: var(--radius); padding: var(--space-4) var(--space-3); display: flex; flex-direction: column; align-items: center; text-align: center; gap: var(--space-2); cursor: pointer; background: var(--sv-surface); transition: border-color var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out); }
.stm-dropzone.dragging { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.stm-drop-title { font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); word-break: break-all; line-height: 1.4; max-width: 100%; }
.stm-progress-box { width: 100%; max-width: 420px; display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface-elevated); }
.stm-progress-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: var(--text-2xs); color: var(--sv-ink-dim); }
.stm-progress-track { width: 100%; height: 6px; border-radius: 999px; background: var(--sv-line); overflow: hidden; }
.stm-progress-fill { height: 100%; background: var(--sv-pink-deep); transition: width var(--dur-fast) var(--ease-out); }
.stm-scan-meta { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); font-size: var(--text-xs); color: var(--sv-ink-dim); }
.stm-conflict-row { display: flex; align-items: center; gap: var(--space-1-5); }
.stm-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: var(--space-2); }
.stm-cat { border: var(--bw-thin) solid var(--sv-line); border-radius: var(--radius); padding: var(--space-2-5); display: flex; flex-direction: column; gap: var(--space-1); background: var(--sv-surface-elevated); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-out); }
.stm-cat.checked { border-color: var(--sv-pink-deep); }
.stm-cat.empty { opacity: 0.55; cursor: default; }
.stm-cat-top { display: flex; align-items: center; gap: var(--space-1-5); font-size: var(--text-sm); color: var(--sv-ink); }
.stm-cat-count { margin-left: auto; font-size: var(--text-2xs); font-weight: 600; color: var(--sv-ink-dim); }
.stm-cat-desc { font-size: var(--text-2xs); color: var(--sv-ink-dim); line-height: 1.4; }
.stm-cat-preview { font-size: var(--text-2xs); color: var(--sv-ink-faint); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.stm-cat-warn { font-size: var(--text-2xs); color: var(--sv-red); }
.stm-warnings { border-left: 2px solid var(--sv-line-strong); padding-left: var(--space-3); display: flex; flex-direction: column; gap: var(--space-1); }
.stm-sticky-bar { position: sticky; bottom: 0; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); padding: var(--space-2-5) var(--space-3); border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-paper); box-shadow: var(--shadow-sm); }
.stm-receipt { border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); padding: var(--space-3); display: flex; flex-direction: column; gap: var(--space-1-5); background: var(--sv-surface-elevated); }
.stm-receipt-row { display: flex; justify-content: space-between; font-size: var(--text-xs); }
.stm-zero-margin { margin: 0; }
</style>
