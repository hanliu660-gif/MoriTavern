<script setup lang="ts">
// 原生 Kedai 整库迁入页签（本机目录自动探测 / 手动路径 / 上传 ZIP 或 kedai.db）
// 完整带入角色、聊天、世界书、记忆、任务、技能、脚本、全部累计 Token 用量与配套配置/图片/插件。
import { onMounted, reactive, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { inTauri, isAndroid, restartApp } from '../platform';
import { askConfirm, showToast } from '../composables/useFeedback';
import * as api from '../api';
import type {
  DetectedKedaiInstall,
  KedaiImportOptions,
  KedaiImportReport,
  KedaiScanReport,
} from '../api';

const props = defineProps<{
  initialFile?: File | null;
}>();

const store = useAppStore();

const sourceMode = ref<'local' | 'file'>(isAndroid || props.initialFile ? 'file' : 'local');
const detecting = ref(false);
const installs = ref<DetectedKedaiInstall[]>([]);
const manualPath = ref('');
const uploadedFile = ref<File | null>(null);
const fileInput = ref<HTMLInputElement | null>(null);
const dragging = ref(false);

const scanning = ref(false);
const importing = ref(false);
const scan = ref<KedaiScanReport | null>(null);
const report = ref<KedaiImportReport | null>(null);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const options = reactive<KedaiImportOptions>({
  mode: 'merge',
  include_usage: true,
  include_configs: true,
  include_settings: false,
  include_files: true,
});

function formatNum(n: number): string {
  if (!Number.isFinite(n)) return '0';
  return n.toLocaleString('zh-CN');
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

async function runDetect(): Promise<void> {
  detecting.value = true;
  feedback.value = null;
  try {
    installs.value = await api.detectLocalKedaiInstalls();
    if (installs.value.length > 0 && !manualPath.value) {
      manualPath.value = installs.value[0].path;
    }
  } catch (e) {
    feedback.value = { kind: 'err', text: `自动探测失败：${(e as Error).message}` };
  } finally {
    detecting.value = false;
  }
}

function pickInstall(inst: DetectedKedaiInstall): void {
  manualPath.value = inst.path;
  void runLocalScan();
}

async function runLocalScan(): Promise<void> {
  const path = manualPath.value.trim();
  if (!path || scanning.value) return;
  scanning.value = true;
  feedback.value = null;
  report.value = null;
  try {
    scan.value = await api.scanLocalKedai(path);
  } catch (e) {
    scan.value = null;
    feedback.value = { kind: 'err', text: `扫描失败：${(e as Error).message}` };
  } finally {
    scanning.value = false;
  }
}

async function handlePickedFile(file: File): Promise<void> {
  uploadedFile.value = file;
  scanning.value = true;
  feedback.value = null;
  report.value = null;
  try {
    scan.value = await api.scanUploadedKedaiFile(file);
  } catch (e) {
    scan.value = null;
    feedback.value = { kind: 'err', text: `解析失败：${(e as Error).message}` };
  } finally {
    scanning.value = false;
  }
}

function onFileChange(ev: Event): void {
  const input = ev.target as HTMLInputElement;
  const f = input.files?.[0];
  input.value = '';
  if (f) void handlePickedFile(f);
}

function onDrop(ev: DragEvent): void {
  dragging.value = false;
  const f = ev.dataTransfer?.files?.[0];
  if (f) void handlePickedFile(f);
}

async function runImport(): Promise<void> {
  if (!scan.value || importing.value) return;
  if (options.mode === 'replace') {
    const ok = await askConfirm({
      title: '确认整库覆盖迁入',
      message:
        '将先为当前森屿酒馆数据库生成自动快照备份（存放在 data/backups/），然后用所选原生 Kedai 整库完全替换现有记录与累计统计。确定继续吗？',
      confirmText: '自动备份并覆盖迁入',
      danger: true,
    });
    if (!ok) return;
  }

  importing.value = true;
  feedback.value = null;
  report.value = null;
  try {
    const res =
      sourceMode.value === 'local'
        ? await api.importLocalKedai(manualPath.value.trim(), { ...options })
        : await api.importUploadedKedaiFile(uploadedFile.value!, { ...options });
    report.value = res;
    feedback.value = {
      kind: 'ok',
      text: `迁入完成：共写入 ${res.tables_imported} 张表（${formatNum(res.rows_imported)} 条记录）、${res.configs_copied.length} 份配置与 ${res.files_copied} 个媒体/扩展文件。当前累计 Token：${formatNum(res.global_total_tokens_after)}。`,
    };
    showToast('原生 Kedai 整库迁入完成', 'success');
    // 立即刷新前端已加载的角色/会话/设置/用量
    await Promise.allSettled([
      store.loadCharacters(),
      store.loadSettings(),
      store.loadWorldBooks(),
      store.loadQuickReplies(),
    ]);
  } catch (e) {
    feedback.value = { kind: 'err', text: `迁入失败：${(e as Error).message}` };
  } finally {
    importing.value = false;
  }
}

async function onRestartApp(): Promise<void> {
  if (inTauri) {
    await restartApp();
  } else {
    window.location.reload();
  }
}

onMounted(() => {
  if (props.initialFile) {
    sourceMode.value = 'file';
    void handlePickedFile(props.initialFile);
  } else {
    void runDetect();
  }
});

watch(
  () => props.initialFile,
  (f) => {
    if (!f) return;
    sourceMode.value = 'file';
    void handlePickedFile(f);
  },
);
</script>

<template>
  <div class="km-wrap">
    <!-- 来源模式切换 -->
    <div class="km-mode-bar">
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :class="{ 'sv-btn-on': sourceMode === 'local' }"
        @click="sourceMode = 'local'; scan = null; report = null; feedback = null"
      >
        本机 Kedai 目录
      </button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :class="{ 'sv-btn-on': sourceMode === 'file' }"
        @click="sourceMode = 'file'; scan = null; report = null; feedback = null"
      >
        上传数据 ZIP / kedai.db
      </button>
      <span class="km-pill-tip">含全部累计 Token · 写前自动备份</span>
    </div>

    <!-- 来源 1：本机原生 Kedai 目录 -->
    <div v-if="sourceMode === 'local'" class="km-box">
      <div class="km-row-head">
        <span class="km-label">自动探测本机原生 Kedai 安装目录</span>
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="detecting" @click="runDetect">
          {{ detecting ? '探测中…' : '重新探测' }}
        </button>
      </div>

      <div v-if="installs.length > 0" class="km-detected-list">
        <button
          v-for="inst in installs"
          :key="inst.path"
          type="button"
          class="km-detected-card"
          :class="{ active: manualPath === inst.path }"
          @click="pickInstall(inst)"
        >
          <div class="km-det-top">
            <strong>{{ inst.label }}</strong>
            <span class="km-det-tok">累计 {{ formatNum(inst.global_total_tokens) }} Token</span>
          </div>
          <div class="km-det-path">{{ inst.path }}</div>
          <div class="km-det-meta">
            {{ inst.characters }} 角色 · {{ inst.sessions }} 会话 · {{ formatNum(inst.messages) }} 消息 · {{ formatBytes(inst.db_size_bytes) }}
          </div>
        </button>
      </div>
      <div v-else-if="!detecting" class="km-hint">
        未自动探测到原生 Kedai 数据目录（如在手机上未授予公共目录权限，可切换右侧「上传数据 ZIP / kedai.db」直接导入）。
      </div>

      <div class="km-path-row">
        <input
          v-model="manualPath"
          type="text"
          class="sv-input"
          placeholder="填写原生 Kedai 的 data 目录或 Kedai-Data 根目录路径…"
          @keyup.enter="runLocalScan"
        />
        <button
          type="button"
          class="sv-btn primary sv-btn-sm"
          :disabled="scanning || !manualPath.trim()"
          @click="runLocalScan"
        >
          {{ scanning ? '扫描中…' : '只读扫描' }}
        </button>
      </div>
    </div>

    <!-- 来源 2：上传 .zip 或 kedai.db -->
    <div v-else class="km-box">
      <div
        class="km-dropzone"
        :class="{ dragging }"
        @dragover.prevent="dragging = true"
        @dragleave.prevent="dragging = false"
        @drop.prevent="onDrop"
        @click="fileInput?.click()"
      >
        <strong v-if="uploadedFile">{{ uploadedFile.name }}（{{ formatBytes(uploadedFile.size) }}）</strong>
        <strong v-else>点击或拖入原生 Kedai 数据目录 .zip 或 kedai.db 文件</strong>
        <span class="km-hint">
          支持最大 1 GB 整包压缩文件（把旧 Kedai 的 <code>data</code> 目录打包为 .zip 即可带入头像、图片、预设与插件）；也可直接选单个 <code>kedai.db</code> 导入全部记录与累计 Token。
        </span>
        <button type="button" class="sv-btn primary sv-btn-sm" @click.stop="fileInput?.click()">
          {{ scanning ? '正在解析…' : uploadedFile ? '更换文件' : '选择文件' }}
        </button>
      </div>
      <input
        ref="fileInput"
        type="file"
        :accept="isAndroid ? undefined : '.zip,.db,application/zip,application/octet-stream'"
        class="hidden"
        @change="onFileChange"
      />
    </div>

    <!-- 反馈条 -->
    <div v-if="feedback" class="sv-feedback" :class="feedback.kind === 'ok' ? 'ok' : 'err'">
      {{ feedback.text }}
    </div>

    <!-- 扫描结果预览与导入配置 -->
    <template v-if="scan">
      <div class="km-box">
        <div class="km-row-head">
          <span class="km-label">源库扫描摘要</span>
          <span class="km-hint">库文件 {{ formatBytes(scan.db_size_bytes) }}</span>
        </div>

        <!-- 累计用量高亮卡 -->
        <div class="km-usage-banner">
          <div class="km-usage-stat">
            <span class="km-usage-k">全局累计 Token</span>
            <strong class="km-usage-v">{{ formatNum(scan.global_total_tokens) }}</strong>
            <span class="km-usage-sub">输入 {{ formatNum(scan.global_prompt_tokens) }} / 输出 {{ formatNum(scan.global_completion_tokens) }}</span>
          </div>
          <div class="km-usage-stat">
            <span class="km-usage-k">会话 / 任务用量</span>
            <strong class="km-usage-v">{{ formatNum(scan.session_usage_total_tokens + scan.task_usage_total_tokens) }}</strong>
            <span class="km-usage-sub">{{ scan.session_usage_rows }} 条会话统计 · {{ scan.task_usage_rows }} 条任务统计 · {{ scan.llm_requests_count }} 条调用日志</span>
          </div>
        </div>

        <!-- 业务资产网格 -->
        <div class="km-stat-grid">
          <div class="km-stat-cell"><b>{{ scan.characters }}</b><span>角色卡</span></div>
          <div class="km-stat-cell"><b>{{ scan.sessions }}</b><span>会话</span></div>
          <div class="km-stat-cell"><b>{{ formatNum(scan.messages) }}</b><span>消息楼数</span></div>
          <div class="km-stat-cell"><b>{{ scan.world_books }}</b><span>世界书</span></div>
          <div class="km-stat-cell"><b>{{ scan.memory_entries }}</b><span>记忆条目</span></div>
          <div class="km-stat-cell"><b>{{ scan.tasks }}</b><span>任务记录</span></div>
          <div class="km-stat-cell"><b>{{ scan.skills }}</b><span>技能</span></div>
          <div class="km-stat-cell"><b>{{ scan.quick_replies + scan.user_scripts }}</b><span>快回 / 脚本</span></div>
        </div>

        <div v-if="scan.config_files.length > 0 || scan.asset_file_count > 0 || scan.has_settings_json" class="km-hint">
          配套文件：{{ scan.config_files.length }} 份配置文件{{ scan.has_settings_json ? '（另含 settings.json）' : '' }} · {{ scan.asset_file_count }} 个头像/图片/插件文件（{{ formatBytes(scan.asset_total_bytes) }}）
        </div>
      </div>

      <!-- 导入策略与勾选项 -->
      <div class="km-box">
        <div class="km-label">导入模式与范围</div>
        <div class="km-strategy-row">
          <label class="km-radio-card" :class="{ active: options.mode === 'merge' }">
            <input v-model="options.mode" type="radio" value="merge" />
            <div>
              <b>智能合并（推荐）</b>
              <span>保留森屿现有数据，导入新增角色/会话/任务/记忆，并将累计 Token 自动累加合并</span>
            </div>
          </label>
          <label class="km-radio-card" :class="{ active: options.mode === 'replace' }">
            <input v-model="options.mode" type="radio" value="replace" />
            <div>
              <b>整库完全覆盖</b>
              <span>先自动快照备份当前库，再用旧 Kedai 整库原样覆盖（适合首次完整接管）</span>
            </div>
          </label>
        </div>

        <div class="km-checks">
          <label class="km-check">
            <input v-model="options.include_usage" type="checkbox" />
            <span>包含全部累计用量统计（全局 / 会话 / 任务 Token 与 LLM 调用记录）</span>
          </label>
          <label class="km-check">
            <input v-model="options.include_configs" type="checkbox" />
            <span>包含配套配置（预设、人设面具、全局正则、群聊、记忆表、TTS、执行流程等）</span>
          </label>
          <label class="km-check">
            <input v-model="options.include_files" type="checkbox" />
            <span>包含头像、生图画廊、预设文件、插件与扩展目录</span>
          </label>
          <label v-if="scan.has_settings_json" class="km-check">
            <input v-model="options.include_settings" type="checkbox" />
            <span>同时导入原 Kedai 的 API 连接与模型配置（<code>settings.json</code>，会覆盖当前连接配置）</span>
          </label>
        </div>

        <div class="km-actions">
          <button
            type="button"
            class="sv-btn primary"
            :disabled="importing"
            @click="runImport"
          >
            {{ importing ? '正在安全备份并迁入…' : options.mode === 'replace' ? '备份当前库并整库覆盖迁入' : '开始智能合并迁入' }}
          </button>
        </div>
      </div>
    </template>

    <!-- 迁入完成回执 -->
    <div v-if="report" class="km-box km-receipt">
      <div class="km-row-head">
        <span class="km-label">迁入回执</span>
        <button
          v-if="report.restart_recommended"
          type="button"
          class="sv-btn primary sv-btn-sm"
          @click="onRestartApp"
        >
          立即重启让全部配置生效
        </button>
      </div>
      <div class="km-hint">
        当前全局累计 Token：<b>{{ formatNum(report.global_total_tokens_after) }}</b>（输入 {{ formatNum(report.global_prompt_tokens_after) }} / 输出 {{ formatNum(report.global_completion_tokens_after) }}）
      </div>
      <div v-if="report.backup_path" class="km-hint">
        写前安全快照：<code>{{ report.backup_path }}</code>
      </div>
      <div v-if="report.warnings.length > 0" class="km-hint">
        提示：{{ report.warnings.join('；') }}
      </div>
    </div>
  </div>
</template>

<style scoped>
.km-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.km-mode-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.km-mode-bar .sv-btn-on {
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
  border-color: var(--sv-pink-deep);
}
.km-pill-tip {
  margin-left: auto;
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  padding: 2px 8px;
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.km-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.km-row-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.km-label {
  font-size: var(--text-sm);
  font-weight: 800;
  color: var(--sv-ink);
}
.km-hint {
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  line-height: 1.5;
  word-break: break-all;
}
.km-detected-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.km-detected-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
  text-align: left;
  cursor: pointer;
}
.km-detected-card.active,
.km-detected-card:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.km-det-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.km-det-tok {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-pink-deep);
}
.km-det-path {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
  word-break: break-all;
}
.km-det-meta {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.km-path-row {
  display: flex;
  gap: var(--space-2);
}
.km-path-row .sv-input {
  flex: 1;
  min-width: 0;
}
.km-dropzone {
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  gap: var(--space-2);
  padding: var(--space-4);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-surface);
  cursor: pointer;
}
.km-dropzone.dragging {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.km-usage-banner {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}
.km-usage-stat {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-pink-medium);
  background: var(--sv-pink-light);
}
.km-usage-k {
  font-size: var(--text-2xs);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.km-usage-v {
  font-family: var(--font-mono);
  font-size: 18px;
  color: var(--sv-pink-deep);
}
.km-usage-sub {
  font-size: var(--text-2xs);
  color: var(--sv-ink-dim);
}
.km-stat-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--space-1-5);
}
.km-stat-cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: var(--space-2) var(--space-1);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-white);
}
.km-stat-cell b {
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.km-stat-cell span {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.km-strategy-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}
.km-radio-card {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
  cursor: pointer;
}
.km-radio-card.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.km-radio-card b {
  display: block;
  font-size: var(--text-xs);
  color: var(--sv-ink);
  margin-bottom: 2px;
}
.km-radio-card span {
  display: block;
  font-size: var(--text-2xs);
  color: var(--sv-ink-dim);
  line-height: 1.45;
}
.km-checks {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.km-check {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: var(--text-xs);
  color: var(--sv-ink);
  cursor: pointer;
}
.km-actions {
  display: flex;
  justify-content: flex-end;
}
@media (max-width: 640px) {
  .km-usage-banner,
  .km-strategy-row {
    grid-template-columns: minmax(0, 1fr);
  }
  .km-stat-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
