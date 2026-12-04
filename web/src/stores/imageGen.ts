// 全栈生图 Pinia Store（L2）：管理生图配置缓存、并发任务阶段、灯箱/局部重绘态、
// 隐私模糊开关与消息插画实时回写。
import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import {
  getImageGenConfig,
  updateImageGenConfig,
  generateImageForMessage,
  generateImageDirect,
  cancelImageGenJob,
  mutateMessageImageSlot,
  rewriteImageSlot,
  inpaintImageSlot,
  type ImageGenConfig,
  type GeneratedImageItem,
  type GeneratedImageSlot,
} from '../api/imageGen';
import { ApiError } from '../api/client';
import { extractInlineImageTags } from '../utils/imageTags';
import { showToast, askConfirm } from '../composables/useFeedback';

export interface ActiveImageJob {
  jobId: string;
  sessionId: string;
  messageId: number;
  slotId: string;
  phase: 'directing' | 'generating' | 'saving';
  aspect: string;
  anchorText?: string;
}

export interface LightboxTarget {
  sessionId: string;
  messageId: number;
  slotId: string;
  itemIndex: number;
}

export interface InpaintTarget {
  sessionId: string;
  messageId: number;
  slotId: string;
  item: GeneratedImageItem;
}

type SlotsSyncHandler = (sessionId: string, messageId: number, slots: GeneratedImageSlot[]) => void;
let syncHandler: SlotsSyncHandler | null = null;

/** 由聊天域注册回调，把落库后的 slots 实时合并到当前会话消息列表，避免跨 store 循环依赖。 */
export function registerImageSlotsSyncHandler(fn: SlotsSyncHandler): void {
  syncHandler = fn;
}

export const useImageGenStore = defineStore('app.imageGen', () => {
  const config = ref<ImageGenConfig | null>(null);
  const loadingConfig = ref(false);
  const savingConfig = ref(false);
  const activeJobs = ref<Record<string, ActiveImageJob>>({});
  const lightbox = ref<LightboxTarget | null>(null);
  const inpaintTarget = ref<InpaintTarget | null>(null);
  const privacyBlur = ref(false);

  const enabled = computed(() => Boolean(config.value?.enabled));

  async function ensureLoaded(force = false): Promise<ImageGenConfig | null> {
    if (config.value && !force) return config.value;
    if (loadingConfig.value) return config.value;
    loadingConfig.value = true;
    try {
      const cfg = await getImageGenConfig();
      config.value = cfg;
      privacyBlur.value = Boolean(cfg.display.privacy_blur_default);
      return cfg;
    } catch {
      return null;
    } finally {
      loadingConfig.value = false;
    }
  }

  async function saveConfig(next: ImageGenConfig): Promise<ImageGenConfig> {
    savingConfig.value = true;
    try {
      const saved = await updateImageGenConfig(next);
      config.value = saved;
      return saved;
    } finally {
      savingConfig.value = false;
    }
  }

  function jobsForMessage(messageId: number): ActiveImageJob[] {
    return Object.values(activeJobs.value).filter((j) => j.messageId === messageId);
  }

  function makeJobId(): string {
    return typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `img-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  }

  async function generateForMessage(opts: {
    sessionId: string;
    messageId: number;
    slotId?: string;
    swipeIndex?: number;
    anchorText?: string;
    promptOverride?: string;
    negativeOverride?: string;
    captionOverride?: string;
    aspectOverride?: string;
    profileIdOverride?: string;
    styleIdOverride?: string;
    seedOverride?: number;
    position?: string;
    confirmedSpend?: boolean;
  }): Promise<GeneratedImageSlot[] | null> {
    const cfg = await ensureLoaded();
    if (!cfg) {
      showToast('生图配置加载失败', 'error');
      return null;
    }

    const jobId = makeJobId();
    const slotId = opts.slotId || makeJobId();
    const aspect = opts.aspectOverride || cfg.display.default_aspect || '2:3';
    const initialPhase = opts.promptOverride ? 'generating' : (cfg.director.enabled ? 'directing' : 'generating');

    activeJobs.value = {
      ...activeJobs.value,
      [jobId]: {
        jobId,
        sessionId: opts.sessionId,
        messageId: opts.messageId,
        slotId,
        phase: initialPhase,
        aspect,
        anchorText: opts.anchorText,
      },
    };

    // 体验优化：析词阶段 2.5s 后平滑过渡到「绘图中」反馈
    const phaseTimer = initialPhase === 'directing'
      ? setTimeout(() => {
          const cur = activeJobs.value[jobId];
          if (cur && cur.phase === 'directing') {
            activeJobs.value = {
              ...activeJobs.value,
              [jobId]: { ...cur, phase: 'generating' },
            };
          }
        }, 2500)
      : null;

    try {
      const res = await generateImageForMessage({
        session_id: opts.sessionId,
        message_id: opts.messageId,
        slot_id: slotId,
        swipe_index: opts.swipeIndex,
        anchor_text: opts.anchorText,
        prompt_override: opts.promptOverride,
        negative_override: opts.negativeOverride,
        caption_override: opts.captionOverride,
        aspect_override: opts.aspectOverride,
        profile_id_override: opts.profileIdOverride,
        style_id_override: opts.styleIdOverride,
        seed_override: opts.seedOverride,
        position: opts.position,
        confirmed_spend: opts.confirmedSpend,
        job_id: jobId,
      });
      syncHandler?.(opts.sessionId, opts.messageId, res.slots);
      return res.slots;
    } catch (e: unknown) {
      if (e instanceof ApiError && e.code === 'ANLAS_CONFIRM_REQUIRED' && !opts.confirmedSpend) {
        const ok = await askConfirm({
          title: 'NovelAI Anlas 花费确认',
          message: e.message,
          confirmText: '确认继续生成',
          cancelText: '取消',
        });
        if (ok) {
          return generateForMessage({ ...opts, slotId, confirmedSpend: true });
        }
        return null;
      }
      const msg = e instanceof Error ? e.message : String(e);
      if (!msg.includes('已取消')) {
        showToast(`生图失败：${msg}`, 'error');
      }
      return null;
    } finally {
      if (phaseTimer) clearTimeout(phaseTimer);
      const next = { ...activeJobs.value };
      delete next[jobId];
      activeJobs.value = next;
    }
  }

  /** 响应 `/img` 命令：直接生图并挂载到最近一条消息，或直接预览提示。 */
  async function generateFromSlash(opts: {
    sessionId: string;
    targetMessageId?: number;
    prompt: string;
    aspect?: string;
    negative?: string;
    profileId?: string;
  }): Promise<boolean> {
    if (!opts.prompt.trim()) {
      showToast('用法：/img <画面描述> [--aspect 2:3] [--neg 负向词]', 'info');
      return false;
    }
    if (opts.targetMessageId && opts.targetMessageId > 0) {
      const slots = await generateForMessage({
        sessionId: opts.sessionId,
        messageId: opts.targetMessageId,
        promptOverride: opts.prompt,
        negativeOverride: opts.negative,
        aspectOverride: opts.aspect,
        profileIdOverride: opts.profileId,
        captionOverride: opts.prompt.slice(0, 18),
      });
      return Boolean(slots);
    }
    try {
      const res = await generateImageDirect({
        prompt: opts.prompt,
        negative_prompt: opts.negative,
        aspect: opts.aspect,
        profile_id: opts.profileId,
      });
      showToast(`已生成插画（${res.item.width}×${res.item.height}）`, 'success');
      return true;
    } catch (e: unknown) {
      showToast(`生图失败：${e instanceof Error ? e.message : String(e)}`, 'error');
      return false;
    }
  }

  /** 主回复完成后的自动双轨触发：优先命中 A 轨内联标签，否则检查 B 轨自动析图。 */
  async function handleAssistantReplyCompleted(
    sessionId: string,
    messageId: number,
    content: string,
    swipeIndex = 0,
  ): Promise<void> {
    const cfg = await ensureLoaded();
    if (!cfg || !cfg.enabled || messageId <= 0 || !content.trim()) return;

    const tags = extractInlineImageTags(content, cfg.tag_rules);
    if (tags.length > 0 && cfg.tag_rules.auto_generate_inline_tags) {
      const limit = Math.max(1, Math.min(4, cfg.director.max_images_per_turn || 2));
      for (const tag of tags.slice(0, limit)) {
        void generateForMessage({
          sessionId,
          messageId,
          swipeIndex,
          anchorText: tag.raw,
          promptOverride: tag.tags || tag.description,
          negativeOverride: tag.negative || undefined,
          captionOverride: tag.description.slice(0, 18),
          position: cfg.display.layout,
        });
      }
      return;
    }

    if (cfg.director.enabled && cfg.director.auto_after_reply) {
      void generateForMessage({
        sessionId,
        messageId,
        swipeIndex,
        position: cfg.display.layout,
      });
    }
  }

  async function rewriteSlot(opts: {
    sessionId: string;
    messageId: number;
    slotId: string;
    originalPrompt: string;
    originalNegative?: string;
    instruction: string;
    aspect?: string;
    profileId?: string;
  }): Promise<GeneratedImageSlot[] | null> {
    const jobId = makeJobId();
    activeJobs.value = {
      ...activeJobs.value,
      [jobId]: {
        jobId,
        sessionId: opts.sessionId,
        messageId: opts.messageId,
        slotId: opts.slotId,
        phase: 'directing',
        aspect: opts.aspect || '2:3',
      },
    };
    try {
      const res = await rewriteImageSlot({
        session_id: opts.sessionId,
        message_id: opts.messageId,
        slot_id: opts.slotId,
        original_prompt: opts.originalPrompt,
        original_negative: opts.originalNegative,
        instruction: opts.instruction,
        aspect: opts.aspect,
        profile_id: opts.profileId,
        confirmed_spend: true,
      });
      syncHandler?.(opts.sessionId, opts.messageId, res.slots);
      showToast('已按指令重写并生成新版本', 'success');
      return res.slots;
    } catch (e: unknown) {
      showToast(`AI 改图失败：${e instanceof Error ? e.message : String(e)}`, 'error');
      return null;
    } finally {
      const next = { ...activeJobs.value };
      delete next[jobId];
      activeJobs.value = next;
    }
  }

  async function runInpaint(opts: {
    sessionId: string;
    messageId: number;
    slotId: string;
    sourceImageId: string;
    maskBase64: string;
    prompt: string;
    negativePrompt?: string;
    denoisingStrength?: number;
    profileId?: string;
  }): Promise<GeneratedImageSlot[] | null> {
    const jobId = makeJobId();
    activeJobs.value = {
      ...activeJobs.value,
      [jobId]: {
        jobId,
        sessionId: opts.sessionId,
        messageId: opts.messageId,
        slotId: opts.slotId,
        phase: 'generating',
        aspect: '2:3',
      },
    };
    try {
      const res = await inpaintImageSlot({
        session_id: opts.sessionId,
        message_id: opts.messageId,
        slot_id: opts.slotId,
        source_image_id: opts.sourceImageId,
        mask_base64: opts.maskBase64,
        prompt: opts.prompt,
        negative_prompt: opts.negativePrompt,
        denoising_strength: opts.denoisingStrength,
        profile_id: opts.profileId,
      });
      syncHandler?.(opts.sessionId, opts.messageId, res.slots);
      showToast('局部重绘完成，已追加为新版本', 'success');
      return res.slots;
    } catch (e: unknown) {
      showToast(`局部重绘失败：${e instanceof Error ? e.message : String(e)}`, 'error');
      return null;
    } finally {
      const next = { ...activeJobs.value };
      delete next[jobId];
      activeJobs.value = next;
    }
  }

  async function mutateSlot(
    sessionId: string,
    messageId: number,
    slotId: string,
    action: 'select' | 'delete_item' | 'delete_slot',
    index?: number,
  ): Promise<GeneratedImageSlot[] | null> {
    try {
      const slots = await mutateMessageImageSlot(sessionId, messageId, {
        slot_id: slotId,
        action,
        index,
      });
      syncHandler?.(sessionId, messageId, slots);
      return slots;
    } catch (e: unknown) {
      showToast(`操作失败：${e instanceof Error ? e.message : String(e)}`, 'error');
      return null;
    }
  }

  async function cancelJob(jobId: string): Promise<void> {
    try {
      await cancelImageGenJob(jobId);
    } finally {
      const next = { ...activeJobs.value };
      delete next[jobId];
      activeJobs.value = next;
    }
  }

  function openLightbox(target: LightboxTarget): void {
    lightbox.value = target;
  }

  function closeLightbox(): void {
    lightbox.value = null;
  }

  function openInpaint(target: InpaintTarget): void {
    inpaintTarget.value = target;
  }

  function closeInpaint(): void {
    inpaintTarget.value = null;
  }

  function togglePrivacyBlur(): void {
    privacyBlur.value = !privacyBlur.value;
  }

  return {
    config,
    loadingConfig,
    savingConfig,
    activeJobs,
    lightbox,
    inpaintTarget,
    privacyBlur,
    enabled,
    ensureLoaded,
    saveConfig,
    jobsForMessage,
    generateForMessage,
    generateFromSlash,
    handleAssistantReplyCompleted,
    rewriteSlot,
    runInpaint,
    mutateSlot,
    cancelJob,
    openLightbox,
    closeLightbox,
    openInpaint,
    closeInpaint,
    togglePrivacyBlur,
  };
});
