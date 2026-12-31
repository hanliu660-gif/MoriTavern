// 资源型数据 store:世界书 / 快速回复 / 音频播放器 的加载与 CRUD。
// 从 store.ts 按领域拆分;均为独立资源,不引用其他 store。
// 各弹窗开关(worldBooksOpen 等)在 uiPrefs store。
import { defineStore } from 'pinia';
import { ref } from 'vue';
import * as api from '../api';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';

export const useResourcesStore = defineStore('app.resources', () => {
  // ===== 状态 =====
  const worldBooks = ref<api.WorldBookRecord[]>([]);
  /** 独立世界书列表加载错误:面板据此显示错误而非「暂无独立世界书」 */
  const worldBooksError = ref<string | null>(null);
  const quickReplies = ref<api.QuickReplyRecord[]>([]);
  const audio = ref<api.AudioState | null>(null);

  // ===== 世界书 =====
  async function loadWorldBooks(): Promise<void> {
    try {
      worldBooks.value = await api.listWorldBooks();
      worldBooksError.value = null;
    } catch (e) {
      // 不 rethrow:PromptManager 的 onMounted 无 try/catch,rethrow 会变成
      // unhandled rejection;错误通过 store 状态交给面板展示(WorldBooksModal)。
      worldBooksError.value = (e as Error).message;
      console.error('加载世界书失败', e);
    }
  }

  async function uploadWorldBook(file: File, characterId?: string): Promise<api.WorldBookRecord> {
    const record = await api.uploadWorldBook(file, characterId);
    await loadWorldBooks();
    return record;
  }

  async function updateWorldBook(id: string, patch: { enabled?: boolean; character_id?: string; name?: string }): Promise<void> {
    const updated = await api.updateWorldBook(id, patch);
    const idx = worldBooks.value.findIndex((b) => b.id === id);
    if (idx !== -1) worldBooks.value[idx] = updated;
    broadcastCardEvent('worldinfo_updated', updated.name, { entries: [] });
  }

  async function deleteWorldBook(id: string): Promise<void> {
    await api.deleteWorldBook(id);
    await loadWorldBooks();
  }

  // ===== 快速回复(阶段四 4b) =====
  let quickRequest = 0;
  function applyQuickReplies(rows: api.QuickReplyRecord[]) {
    quickRequest++;
    quickReplies.value = rows.map(d => ({ ...d })).sort((a, b) => a.sort_order - b.sort_order);
  }
  async function loadQuickReplies(strict = false): Promise<void> {
    const request = ++quickRequest;
    try {
      const rows = await api.listQuickReplies(true);
      // 服务端按名称分组供模板使用，聊天和编辑器按用户保存的顺序显示。
      if (request === quickRequest) applyQuickReplies(rows);
    } catch (e) {
      if (strict) throw e;
      console.error('加载快速回复失败', e);
    }
  }

  // ===== 音频播放器(阶段五 5a) =====
  async function loadAudio(): Promise<void> {
    try {
      audio.value = await api.getAudio();
    } catch (e) {
      console.error('加载音频配置失败', e);
    }
  }

  /** 保存单通道设置(部分字段合并);成功后回填全量状态 */
  async function saveAudioSettings(
    type: api.AudioChannelType,
    settings: Partial<api.AudioChannelSettings>,
  ): Promise<void> {
    try {
      audio.value = await api.updateAudioSettings(type, settings);
    } catch (e) {
      console.error('音频设置保存失败', e);
      throw e;
    }
  }

  /** 保存单通道播放列表;成功后回填全量状态 */
  async function saveAudioPlaylist(
    type: api.AudioChannelType,
    tracks: api.AudioTrack[],
  ): Promise<void> {
    try {
      audio.value = await api.updateAudioPlaylist(type, tracks);
    } catch (e) {
      console.error('音频播放列表保存失败', e);
      throw e;
    }
  }

  return {
    worldBooks,
    worldBooksError,
    quickReplies,
    audio,
    loadWorldBooks,
    uploadWorldBook,
    updateWorldBook,
    deleteWorldBook,
    loadQuickReplies,
    applyQuickReplies,
    loadAudio,
    saveAudioSettings,
    saveAudioPlaylist,
  };
});
