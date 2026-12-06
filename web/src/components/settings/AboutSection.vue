<script setup lang="ts">
// 设置区:关于 + 场景速查卡（2026-12 v2 升级：每张速查卡支持一键直达对应分区或面板）。
import { onMounted, ref } from 'vue';
import { useAppStore } from '../../store';
import { health } from '../../api/health';
import { ABOUT_SECTIONS, aboutSectionLines, type AboutSectionCopy } from '../../utils/tutorialCopy';

const store = useAppStore();

const props = withDefaults(
  defineProps<{
    show?: boolean;
  }>(),
  {
    show: true,
  },
);

const FALLBACK_VERSION = '0.4.5+st.1';
const version = ref(FALLBACK_VERSION);
onMounted(async () => {
  try {
    const info = await health();
    if (info.version) version.value = info.version;
  } catch {
    // 后端不可达:保留兜底版本号
  }
});

function jumpTo(section: AboutSectionCopy): void {
  const nav = section.nav;
  if (!nav) return;
  if (nav.kind === 'panel') {
    store.openSettingsPanel(nav.panel);
  } else {
    store.openSettingsAt(nav.section);
  }
}

const changelog: string[] = [
  'SillyTavern 7 类一键迁入与原生双向导通：支持只读自动探测本机酒馆目录与 256MB 官方备份 ZIP，按依赖序迁入角色卡、聊天记录、世界书（还原 charLore 绑定）、12 锚点预设、全局正则、快速回复与人设面具（还原角色锁，绝不读取 secrets.json）；7 大类资产全部支持导出回标准 SillyTavern 原生格式',
  '全仓旧设置现代化与新版启航教程 v3：「连接配置」默认主模型速览卡与折叠连接池、「生成与预算」统一圆角滑块卡与快捷胶囊、全站模型选择器统一带搜索、任务模式自动隐藏空主菜单域，配双通道老玩家搬家引导与可视化进度启航',
  '多角色群聊与剧情联动小手机：支持挑选 2 位以上角色卡组建群聊（自然接话 / 轮流 / 点将 3 种策略、消息自动匹配头像署名与音色、输入条上方点将接话）；独立沙盒剧情小手机支持朋友圈动态/点赞/评论角色秒回、角色内心日记与番外小剧场',
  '结构化记忆表与可视化会话压缩:100+ 楼自动维护角色/关系/服饰/背包/地点/事件结构表并随回溯回滚;会话压缩支持副 API 摘要、直接查看编辑、大总结归档与单步撤销恢复原文',
  '局域网直连与 WebDAV 多端同步:同 Wi-Fi 自动跳过代理虚拟网卡发现附近主机，核对 6 位配对码即可双向增量同步角色卡、聊天、世界书、面具与配图（同步前自动备份，绝不覆盖本机密钥）',
  '多面具人设库与全局副 API:支持建多套主角面具并按角色卡单独绑定;连接配置支持指定 1 套全局默认副 API，记忆表 / 会话压缩 / 小手机 / 生图提词自动复用',
  '全栈生图工作台、艺术画廊与多角色 TTS:支持 5 大生图引擎、双轨提词、画风吸收、图文双读角色 DNA、选区精绘、图文书页导出与 Android `.nomedia` 防污染相册;气泡支持按角色专属音色一键朗读',
  '路由体检、剧情分支树、角色书架与新版启航:内置公益站 V1–V4 路由体检与保缓存微扰;可视化剧情分支树与干净 HTML/MD 导出;宽屏角色封面书架;6 步精简新手启航与交互式场景速查卡',
  'Android 真全面屏沉浸与全站动效精修:Edge-to-Edge 状态栏/手势条原生穿透、综合设置 14 项工具原地内嵌消除二次弹窗、顶栏菜单紧凑化与手机快捷工具箱',
  '任务工作台与 ST 深度兼容:完整支持 ST V2/V3 角色卡、世界书、预设、正则、沙盒 HTML/JS 与 MVU 变量;任务模式支持多附件、三档过程视图、自定义流程画布、工作区 diff 回滚与三档命令权限审计',
];
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> 关于</div>

    <div class="sv-data-row about-block">
      <div class="info">
        <b>kedai {{ version }}</b>
        <span>作者：十七凌云(Sata1949)</span>
        <span>遵循 MIT 协议</span>
        <span>感谢您在百忙之中支持此软件。</span>
      </div>
    </div>

    <div class="sv-field-label sub">场景速查手册与新手引导</div>

    <div class="sv-data-row about-block">
      <div class="info">
        <b>新手启航向导</b>
        <span>60 秒完成配色选择、主/副模型配置、局域网搬家与核心玩法速览；可随时重新走一遍。</span>
      </div>
      <button class="sv-btn primary shrink-0 whitespace-nowrap" @click="store.onboardingOpen = true">
        重新打开新手引导
      </button>
    </div>

    <div v-for="section in ABOUT_SECTIONS" :key="section.heading" class="sv-data-row about-block">
      <div class="info">
        <b>{{ section.heading }}</b>
        <span v-for="(line, i) in aboutSectionLines(section)" :key="i" class="ob-fact">{{
          line
        }}</span>
      </div>
      <button
        v-if="section.nav"
        type="button"
        class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
        @click="jumpTo(section)"
      >
        {{ section.navLabel || '直达' }} →
      </button>
    </div>

    <div class="sv-field-label sub">更新亮点</div>
    <div class="sv-data-row about-block">
      <div class="info">
        <span v-for="(item, i) in changelog" :key="i" class="about-line">
          <i class="about-num">{{ i + 1 }}.</i>{{ item }}
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.about-block {
  align-items: flex-start;
  gap: var(--space-3);
}
.about-block .info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  line-height: 1.55;
}
.about-block .info b {
  margin-bottom: calc(var(--space-1) / 2);
}
.about-line {
  display: flex;
  gap: var(--space-1-5);
}
.about-num {
  flex: none;
  font-variant-numeric: tabular-nums;
  opacity: 0.85;
}
</style>
