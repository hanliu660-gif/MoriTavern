<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { health } from '../../api/health';
import { emitOpenExternal } from '../../composables/useExternalLinks';
import { formatBuildInfoText } from './settingsRoutes';
import Logo from '../reader/Logo.vue';

withDefaults(defineProps<{ show?: boolean }>(), { show: true });
const build = ref('');
const unavailable = ref(false);
const license = ref('');
const licenseFailed = ref(false);

async function readVersion() {
  unavailable.value = false;
  try { build.value = formatBuildInfoText(await health()); }
  catch { unavailable.value = true; }
  if (!build.value) unavailable.value = true;
}
onMounted(readVersion);
async function loadLicense() {
  if (license.value) return;
  licenseFailed.value = false;
  try { license.value = (await import('./projectLicense')).projectLicense; }
  catch { licenseFailed.value = true; }
}

</script>

<template>
  <article v-show="show" class="about">
    <header>
      <Logo />
      <h3>森屿酒馆</h3>
      <span>MoriTavern</span>
    </header>
    <dl>
      <div>
        <dt>当前版本</dt>
        <dd v-if="unavailable">暂时无法读取 <button class="sv-btn ghost" @click="readVersion">重试</button></dd>
        <dd v-else>{{ build || '正在读取…' }}</dd>
      </div>
      <div><dt>作者</dt><dd>千飞夏</dd></div>
      <div><dt>致谢</dt><dd>基于十七凌云的 Sata1949/kedai 开发</dd></div>
      <div><dt>项目主页</dt><dd><button class="repo" @click="emitOpenExternal('https://github.com/hanliu660-gif/MoriTavern')">GitHub · MoriTavern ↗</button></dd></div>
    </dl>
    <details class="upd-license" @toggle="($event.target as HTMLDetailsElement).open && loadLicense()">
      <summary>软件许可 · MITNC-1.0（MIT + NO CLAUDE）</summary>
      <p>森屿自有部分适用 MITNC-1.0。上游 Kedai 保留 MIT 许可，第三方内容沿用各自的许可。</p>
      <pre v-if="license" tabindex="0" aria-label="软件许可全文及上游声明">{{ license }}</pre>
      <button v-else-if="licenseFailed" type="button" class="sv-btn ghost" @click="loadLicense">重新读取本机许可</button>
      <span v-else role="status">正在读取本机许可…</span>
    </details>
  </article>
</template>

<style scoped>
.about { max-width:620px; margin:auto; line-height:1.65; font-size:14px }
header { padding:24px 0; text-align:center; color:var(--sv-ink-dim) }
.emblem { display:inline-block; --logoLight:var(--sv-pink); color:var(--sv-pink-deep); width:68px; height:68px }
h3 { font:700 26px/1.4 var(--scene-book,serif); margin:14px 0 3px; letter-spacing:.1em; color:var(--sv-ink) }
dl > div { display:grid; grid-template-columns:5em 1fr; gap:12px; padding:15px 0; border-bottom:1px solid var(--sv-line) }
dt { color:var(--sv-ink-dim) }
dd { margin:0; user-select:text }
.repo { color:var(--sv-pink-deep); font:inherit; text-align:left; padding:0; border:none; background:none; cursor:pointer }
.upd-license {
  margin-top: 10px;
  font-size: 13px;
  line-height: 1.6;
  min-width: 0;
}
.upd-license summary {
  cursor: pointer;
}
.upd-license pre {
  max-height: 40vh;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-size: 12px;
  user-select: text;
}
summary { padding-block:12px; font-weight:600 }
</style>
