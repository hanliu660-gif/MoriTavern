// 角色 store:角色列表 CRUD、当前角色选择、搜索过滤、开场白派生、角色卡脚本授权。
//
// 代际: L2(中层·干 / Orchestration)——Pinia setup store,状态的唯一变更入口。
// 跨 store 引用(切角色时重置 chat 会话状态 / 同步 uiPrefs 的 HTML 渲染开关)均在
// action 运行时解析,setup 阶段不实例化其他 store(断环,见 storeBridge.ts)。
//
// 脚本授权双写(2026-09-14):本地 localStorage 台账(前端沙箱用)+ 后端台账
// (api.grantScriptAuthorization,后端脚本执行门用)。后端用服务端下发的 current_hash，
// 本机使用前端执行面哈希，并核对角色详情中的授权代次。
import { useComposerDraftsStore } from './composerDrafts';
import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import * as api from '../api';
import { isInitVarEntry } from '../mvu/initvar';
import { collectCardScripts } from '../cardScripts';
import {
  LocalScriptAuthorizationStore,
  hashRegexScripts,
  validScriptGeneration,
  type ScriptAuthorizationGrant,
} from '../scriptAuthorization';
import { mergedRegexScripts } from '../utils/regexMerge';
import { showToast } from '../composables/useFeedback';
import {
  readLastCharacterId,
  readLastSessionId,
  removeCharacterPosition,
  writeLastCharacterId,
} from '../lastPosition';
// 跨 store 依赖(M5 断环):当前角色 id 经回调桥(storeBridge.ts)暴露给 chat/uiPrefs,
// 免去它们顶层 import 本 store;本 store 是这两条边的被依赖方。
// chat / uiPrefs 已不再指向本 store,故本 store 对它们的引用(会话重置、渲染开关
// 记忆/加载错误提示)不构成环,保持直接调用。
import { registerCharacterIdProvider } from './storeBridge';
import { useChatStore } from './chat';
import { useRegexScriptsStore } from './regexScripts';
import { useUiPrefsStore } from './uiPrefs';

export const useCharacterStore = defineStore('app.character', () => {
  // ===== 状态 =====
  const characters = ref<api.CharacterRecord[]>([]);
  const currentCharacterId = ref<string | null>(null);
  const searchQuery = ref('');

  // 注册给回调桥(M5 断环):chat/uiPrefs 读当前角色 id 经此取用本 store 实例。
  registerCharacterIdProvider(() => currentCharacterId.value);

  const scriptAuthorizationStore = new LocalScriptAuthorizationStore(localStorage);
  /** 当前角色脚本内容哈希；角色或脚本变化时重算。 */
  const currentScriptHash = ref('');
  // 正则哈希可以提前用于消息缓存，执行脚本还需核对完整的角色详情。
  const scriptSnapshotReady = ref(false);
  const attempts = new Map<string, { revoking: boolean }>();
  const scriptWrites = new Map<string, Promise<void>>();
  /** 角色详情缓存(列表项无 data_raw;卡级脚本收集/initvar 兜底/授权哈希共用) */
  const characterDetails = new Map<string, api.CharacterRecord>();
  /** 详情拉取进行中去重(角色快速切换时避免并发重复请求) */
  const detailInflight = new Map<string, Promise<api.CharacterRecord | null>>();

  /** 拉详情并缓存(失败返回 null,缓存不记失败,下次重试) */
  function fetchCharacterDetail(id: string): Promise<api.CharacterRecord | null> {
    const cached = characterDetails.get(id);
    if (cached) return Promise.resolve(cached);
    const pending = detailInflight.get(id);
    if (pending) return pending;
    const task: Promise<api.CharacterRecord | null> = api
      .getCharacter(id)
      .then((detail) => {
        if (detailInflight.get(id) !== task) return null;
        detailInflight.delete(id);
        if (detail?.id !== id) return null;
        const generation = detail.script_authorization_generation;
        // 旧版或缺字段的详情仍可显示，但不缓存为可执行的快照，重试会重新获取。
        if (!validScriptGeneration(generation)) return detail;
        const previous = scriptAuthorizations.value.find(row => row.characterId === id);
        if (previous && (previous.generation ?? '') !== generation) {
          // 仅删除同一角色的过期本机授权。服务端的代次与授权由导入事务维护。
          scriptAuthorizationStore.revoke(id);
          publishScriptAuthorizations();
        }
        characterDetails.set(id, detail);
        return detail;
      })
      .catch(() => {
        if (detailInflight.get(id) === task) detailInflight.delete(id);
        return null;
      });
    detailInflight.set(id, task);
    return task;
  }
  /**
   * 授权变更信号:grant/revoke/删卡时递增,驱动依赖 localStorage 的
   * currentScriptAuthorized 等 computed 重算。scriptAuthorizationStore 本身
   * 不是响应式对象,若不引入此信号,授权后按钮/面板不会刷新。
   */
  const scriptAuthVersion = ref(0);
  /** 授权列表快照，供设置页查看与逐卡撤销。 */
  const scriptAuthorizations = ref<ScriptAuthorizationGrant[]>(scriptAuthorizationStore.list());

  function publishScriptAuthorizations() {
    scriptAuthorizations.value = scriptAuthorizationStore.list();
    scriptAuthVersion.value += 1;
  }

  // ===== 派生状态 =====
  const currentCharacter = computed(() =>
    characters.value.find((c) => c.id === currentCharacterId.value) ?? null,
  );
  /**
   * 当前角色全部开场(多开场切换用):主开场 first_mes + 备用开场 alternate_greetings,均去空。
   * 空数组 = 无开场;下标即 greeting_index(0=主开场,1..=备用)。
   */
  const currentGreetings = computed<string[]>(() => {
    const c = currentCharacter.value;
    if (!c) return [];
    const list: string[] = [];
    if (c.first_mes?.trim()) list.push(c.first_mes);
    for (const g of c.alternate_greetings ?? []) {
      if (g.trim()) list.push(g);
    }
    return list;
  });
  const currentCharacterName = computed(
    () => currentCharacter.value?.chara_name ?? currentCharacter.value?.name ?? '未选择角色',
  );
  const currentScriptAuthorized = computed(() => {
    const id = currentCharacterId.value;
    // 引用授权变更信号,确保 grant/revoke 后本 computed 重新求值
    void scriptAuthVersion.value;
    return !!id && isCharacterScriptAuthorized(id, currentScriptHash.value);
  });
  /** 仅在本库当前卡有历史授权、但尚未获得完整脚本快照时通知接收端补验。 */
  const importedScriptCheckPending = computed(() => {
    const id = currentCharacterId.value;
    return !!id && !scriptSnapshotReady.value && scriptAuthorizations.value.some(row => row.characterId === id);
  });
  /** 角色列表按搜索词过滤,并按「置顶优先 → 选定排序(默认/名称/最近)」输出 */
  const filteredCharacters = computed(() => {
    const q = searchQuery.value.trim().toLowerCase();
    const list = q
      ? characters.value.filter((c) =>
          [c.chara_name, c.name, c.description].join(' ').toLowerCase().includes(q),
        )
      : [...characters.value];
    const prefs = useUiPrefsStore();
    const pinned = prefs.pinnedCharacterIds;
    const sortMode = prefs.characterSortMode;
    const pinnedIndex = new Map<string, number>();
    pinned.forEach((id, i) => pinnedIndex.set(id, i));
    const origIndex = new Map<string, number>();
    characters.value.forEach((c, i) => origIndex.set(c.id, i));

    list.sort((a, b) => {
      const pa = pinnedIndex.get(a.id) ?? Number.MAX_SAFE_INTEGER;
      const pb = pinnedIndex.get(b.id) ?? Number.MAX_SAFE_INTEGER;
      if (pa !== pb) return pa - pb;
      if (sortMode === 'name') {
        return a.chara_name.localeCompare(b.chara_name, 'zh-CN');
      }
      if (sortMode === 'recent') {
        const ta = Date.parse(a.created_at ?? '') || 0;
        const tb = Date.parse(b.created_at ?? '') || 0;
        if (ta !== tb) return tb - ta;
      }
      return (origIndex.get(a.id) ?? 0) - (origIndex.get(b.id) ?? 0);
    });
    return list;
  });

  // ===== 动作 =====
  let characterListRequest = 0;
  let importVersion = 0;

  function clearMissingCharacter(): void {
    const chat = useChatStore();
    ++selectionVersion;
    failedSelection = undefined;
    chat.beginCharacterSelection(false);
    chat.initVarEntries = {};
    scriptSnapshotReady.value = false;
    currentScriptHash.value = '';
    currentCharacterId.value = null;
  }

  async function loadCharacters(autoSelect = true): Promise<void> {
    const request = ++characterListRequest;
    try {
      const list = await api.listCharacters();
      if (request !== characterListRequest) return;
      const chat = useChatStore();
      characters.value = list;
      if (!chat.chatLoadFailure) useUiPrefsStore().dataLoadError = null;
      if (currentCharacterId.value && !list.some(c => c.id === currentCharacterId.value)) {
        clearMissingCharacter();
      }
      if (autoSelect && !currentCharacterId.value && characters.value.length > 0) {
        // 恢复上次浏览位置:优先上次选中的角色;已删除则回退列表首位并清掉失效记忆
        const lastId = readLastCharacterId();
        const target = lastId && characters.value.some((c) => c.id === lastId)
          ? lastId
          : characters.value[0].id;
        await selectCharacter(target);
      }
    } catch (e) {
      if (request !== characterListRequest || useChatStore().chatLoadFailure) return;
      // 失败浮出水面:静默 catch 会让界面停在空数据且无感知(曾表现为「聊天记录丢失」)
      useUiPrefsStore().dataLoadError = `加载角色列表失败:${(e as Error).message ?? e}`;
    }
  }

  type CharacterTarget = { sessionId?: string; deferFirstSession?: boolean };
  let failedSelection: { id: string; target: CharacterTarget; revision: number } | undefined;

  async function retryDataLoad(): Promise<void> {
    const chat = useChatStore();
    if (chat.loadingHistory) return;
    const cid = currentCharacterId.value;
    if (cid && chat.chatLoadFailure === 'sessions') {
      const failed = failedSelection;
      await selectCharacter(cid, failed?.id === cid && failed.revision === chat.chatRevision ? failed.target : {});
    } else if (cid && chat.chatLoadFailure === 'history' && chat.currentSessionId) {
      await chat.loadHistory(chat.currentSessionId);
    } else {
      await loadCharacters();
    }
  }

  let selectionVersion = 0;
  async function selectCharacter(id: string, target: CharacterTarget = {}): Promise<void> {
    failedSelection = undefined;
    const version = ++selectionVersion;
    const isCurrent = () => version === selectionVersion && currentCharacterId.value === id;
    const chat = useChatStore();
    const revision = chat.beginCharacterSelection();
    chat.initVarEntries = {};
    scriptSnapshotReady.value = false;
    currentScriptHash.value = '';
    currentCharacterId.value = id;
    writeLastCharacterId(id);
    try {
      await restoreCharacter(id, isCurrent, revision, target);
    } catch (e) {
      if (isCurrent() && revision === chat.chatRevision) {
        failedSelection = { id, target, revision };
        chat.finishCharacterSelection(revision, `加载会话失败:${(e as Error)?.message ?? e}`);
      }
    } finally {
      chat.finishCharacterSelection(revision);
    }
  }

  async function restoreCharacter(id: string, isCurrent: () => boolean, revision: number, target: CharacterTarget) {
    const chat = useChatStore();
    const restoring = () => isCurrent() && chat.chatRevision === revision && chat.currentSessionId === null;
    // HTML 渲染开关按角色卡记忆:有记忆用记忆,无记忆回退全局默认
    useUiPrefsStore().syncRenderHtmlToCurrent();
    const selected = characters.value.find((c) => c.id === id);
    // 全局正则库(IMPHUB ⑥):先确保已加载——授权哈希与渲染缓存键都必须覆盖它,
    // 否则「改了全局正则不重渲染」(缓存键闸门)。加载失败静默退化为无全局,不挡选角。
    const regexStore = useRegexScriptsStore();
    const regexReady = regexStore.ensureRegexScriptsLoaded();
    // 这两项只依赖角色编号。先读不写，立即接住失败，避免中途切走时留下未处理的拒绝。
    const initialVars = api.fetchInitVars(id).catch(() => null);
    const sessionList = api.listSessions(id).then(
      (sessions) => ({ sessions }),
      (error: unknown) => ({ error }),
    );
    await regexReady;
    // 无条件计算脚本哈希:无脚本卡也得到合法哈希(空数组 SHA-256),使
    // currentScriptAuthorized 与 authorizeCurrentCharacterScripts 对无脚本卡同样生效,
    // 顶栏 JS 授权按钮常驻可授权/撤销;执行层因脚本数组为空永不执行,无安全影响。
    // 先算 regex-only 哈希(立即可用);后台拉详情,若卡带酒馆助手卡级脚本则重算
    // 含卡级脚本的哈希——执行面变化使旧授权自动失效(需重新授权一次,安全语义如此)。
    // 合并顺序(全局在前、卡级在后)见 utils/regexMerge.ts。
    const regexHash = await hashRegexScripts(
      mergedRegexScripts(regexStore.regexScripts, selected?.regex_scripts ?? []),
    );
    // 迟到守卫:等待期间已切到别的角色则立刻丢弃,不得清空新角色已加载的会话与消息
    if (!isCurrent()) return;
    currentScriptHash.value = regexHash;
    const detailRequest = fetchCharacterDetail(id);
    void detailRequest.then(async (detail) => {
      if (!detail || !isCurrent()) return;
      const cardScripts = collectCardScripts(detail.data_raw as Record<string, unknown> | undefined);
      const next = cardScripts.length === 0 ? regexHash : await hashRegexScripts(
        mergedRegexScripts(regexStore.regexScripts, selected?.regex_scripts ?? []),
        cardScripts,
      );
      if (!isCurrent() || characterDetails.get(id) !== detail || currentScriptHash.value !== regexHash) return;
      currentScriptHash.value = next;
      scriptSnapshotReady.value = regexStore.regexScriptsLoaded;
    });
    if (!restoring()) return;
    // 加载该角色 [InitVar] 初始变量条目(mvu 初始化数据)
    try {
      const initVars = await initialVars;
      // 迟到守卫:以下每个 await 之后都要先核对当前角色,已切走则停止本次加载
      if (!restoring()) return;
      chat.initVarEntries = initVars ?? {};
      // 兜底:端点为空时拉详情从 data_raw 世界书前端侧再过滤(谓词与解析全在前端,
      // 覆盖旧后端谓词大小写敏感漏掉小写 [initvar] 标签的场景——碧蓝卡状态栏全兜底值)
      if (initVars && Object.keys(initVars).length === 0) {
        const detail = await detailRequest;
        if (!restoring()) return;
        const rawEntries = (detail?.data_raw as { character_book?: { entries?: unknown } } | undefined)
          ?.character_book?.entries;
        const list = Array.isArray(rawEntries)
          ? rawEntries
          : rawEntries && typeof rawEntries === 'object'
            ? Object.values(rawEntries)
            : [];
        const fallback: Record<string, string> = {};
        for (const e of list as Array<{ comment?: unknown; content?: unknown }>) {
          if (typeof e?.comment === 'string' && typeof e.content === 'string' && isInitVarEntry(e.comment)) {
            fallback[e.comment] = e.content;
          }
        }
        if (Object.keys(fallback).length > 0) chat.initVarEntries = fallback;
      }
    } catch {
      // 失败兜底为空表同样受守卫约束:已切走时不得把新角色的已加载值清掉
      if (restoring()) chat.initVarEntries = {};
    }
    const result = await sessionList;
    if (!restoring()) return;
    if ('error' in result) throw result.error;
    if (result.sessions.some(item => item.character_id && item.character_id !== id)) {
      throw new Error('会话不属于所选角色，请重试');
    }
    chat.sessions = result.sessions;
    if (target.sessionId) {
      if (!chat.sessions.some(s => s.id === target.sessionId)) {
        throw new Error('所选存档不在该角色的会话列表中，请刷新后重试');
      }
      await chat.switchSession(target.sessionId);
    } else if (chat.sessions.length > 0) {
      const lastSid = readLastSessionId(id);
      const saved = chat.sessions.find(s => s.id === lastSid) ?? chat.sessions[0];
      await chat.switchSession(saved.id);
    } else if (!target.deferFirstSession && characters.value.find(c => c.id === id)?.first_mes) {
      chat.finishCharacterSelection(revision);
      await chat.newSession();
    }
  }

  async function uploadCharacter(file: File): Promise<api.CharacterRecord> {
    const order = ++importVersion;
    const version = selectionVersion;
    const characterId = currentCharacterId.value;
    const chat = useChatStore();
    const { currentSessionId, chatRevision } = chat;
    const record = await api.uploadCharacter(file);
    await loadCharacters(false);
    // 上传成功即已入库。刷新中有更新的选择，或列表未证实新卡时，都留在原位置。
    if (order === importVersion && version === selectionVersion &&
        characterId === currentCharacterId.value && chatRevision === chat.chatRevision &&
        currentSessionId === chat.currentSessionId && characters.value.some(card => card.id === record.id)) {
      await selectCharacter(record.id);
    }
    return record;
  }

  async function deleteCharacter(id: string): Promise<void> {
    attempts.delete(id);
    await api.deleteCharacter(id);
    // 服务端删除已生效，不能让刷新失败或之前发出的查询把旧对象恢复到输入区。
    ++characterListRequest;
    const wasCurrent = currentCharacterId.value === id;
    characters.value = characters.value.filter(card => card.id !== id);
    if (wasCurrent) clearMissingCharacter();
    useComposerDraftsStore().removeChatDrafts({ characterId: id });
    characterDetails.delete(id);
    useUiPrefsStore().removePinnedCharacter(id);
    detailInflight.delete(id);
    scriptAuthorizationStore.revoke(id);
    publishScriptAuthorizations();
    // 一并清理该角色卡的 HTML 渲染开关记忆与浏览位置记忆(随卡删除,不留孤儿数据)
    useUiPrefsStore().removeRenderHtmlOverride(id);
    removeCharacterPosition(id);
    await loadCharacters(wasCurrent);
  }

  /** 同一卡片的写请求依次提交，避免迟到的授权覆盖撤销或补偿撤销误伤新授权。 */
  async function writeScriptGrant(id: string, operation: () => Promise<void>): Promise<void> {
    const previous = scriptWrites.get(id);
    const task = (previous ?? Promise.resolve()).then(operation, operation);
    scriptWrites.set(id, task);
    try { await task; }
    finally { if (scriptWrites.get(id) === task) scriptWrites.delete(id); }
  }

  async function authorizeCurrentCharacterScripts(): Promise<void> {
    const id = currentCharacterId.value;
    const chat = useChatStore();
    if (!id || chat.chatUnavailable) return;
    const revision = chat.chatRevision;
    const version = selectionVersion;
    const before = currentScriptHash.value;
    const attempt = { revoking: false };
    attempts.set(id, attempt);
    const live = () => attempts.get(id) === attempt && currentCharacterId.value === id &&
      selectionVersion === version && chat.chatRevision === revision && !chat.chatUnavailable &&
      currentScriptHash.value === before;
    try {
      const regexStore = useRegexScriptsStore();
      await regexStore.ensureRegexScriptsLoaded();
      if (!live()) return;
      if (!regexStore.regexScriptsLoaded) throw new Error('正则脚本加载失败，请重试');
      const detail = await fetchCharacterDetail(id);
      if (!live()) return;
      if (!detail || detail.id !== id) throw new Error('角色详情未加载，请重试');
      const generation = detail.script_authorization_generation;
      if (!validScriptGeneration(generation)) throw new Error('角色授权版本未能核对，请刷新后重试');
      const scripts = () => hashRegexScripts(
        mergedRegexScripts(regexStore.regexScripts, currentCharacter.value?.regex_scripts ?? []),
        collectCardScripts(detail.data_raw as Record<string, unknown> | undefined),
      );
      const hash = await scripts();
      if (!live()) return;
      if (before && before !== hash) {
        currentScriptHash.value = hash;
        scriptSnapshotReady.value = true;
        showToast('角色脚本已变化，请重新确认授权。', 'info');
        return;
      }
      await writeScriptGrant(id, async () => {
        if (!live()) return;
        const status = await api.getScriptAuthorization(id);
        if (!live()) return;
        if (typeof status?.current_hash !== 'string' || !validScriptGeneration(status.script_authorization_generation)) {
          throw new Error('未能核对脚本版本');
        }
        if (status.script_authorization_generation !== generation) {
          showToast('角色已被重新导入，请确认新的角色详情后再授权。', 'info');
          await resetImportedScriptAuthorizations([id]);
          return;
        }
        // 空字符串表示没有服务端执行脚本，纯前端卡只需要本地授权。
        let granted = false;
        let committed = false;
        try {
          if (status.current_hash && !status.authorized) {
            await api.grantScriptAuthorization(id, status.current_hash, generation);
            granted = true;
          }
          if (!live()) return;
          const latest = await scripts();
          if (!live() || hash !== latest || characterDetails.get(id) !== detail) return;
          scriptAuthorizationStore.grant(id, hash, new Date(), generation);
          committed = true;
          currentScriptHash.value = hash;
          scriptSnapshotReady.value = true;
          publishScriptAuthorizations();
        } finally {
          // 仅撤销这一轮新开的后端授权。原本已有的授权和用户主动排队的撤销不重复处理。
          if (granted && !committed && !attempt.revoking) {
            try { await api.revokeScriptAuthorization(id, generation); }
            catch { showToast('未能撤销已失效的脚本授权，请在设置中核对。', 'error'); }
          }
        }
      });
    } catch (e) {
      if (live() && (e as { status?: number } | null)?.status === 409) {
        showToast('角色或脚本已变化，请重新核对后授权。', 'info');
        await refreshCharacterScripts(id);
        return;
      }
      if (live()) showToast(`脚本授权同步失败：${(e as Error).message}`, 'error');
    } finally {
      if (attempts.get(id) === attempt) attempts.delete(id);
    }
  }

  function revokeCharacterScripts(characterId: string): void {
    const attempt = attempts.get(characterId);
    if (attempt) attempt.revoking = true;
    attempts.delete(characterId);
    scriptAuthorizationStore.revoke(characterId);
    publishScriptAuthorizations();
    void writeScriptGrant(characterId, () => api.revokeScriptAuthorization(characterId)).catch((e) => {
      showToast(`后端撤销脚本授权失败：${(e as Error).message}`, 'error');
    });
  }

  function invalidateCharacterDetail(id: string): void {
    attempts.delete(id);
    if (currentCharacterId.value === id) scriptSnapshotReady.value = false;
    characterDetails.delete(id);
    detailInflight.delete(id);
  }

  /** 保存角色级脚本后清详情缓存并重算当前角色脚本哈希（同步刷新 JS 授权门与沙箱） */
  async function refreshCharacterScripts(id: string): Promise<void> {
    if (!id) return;
    invalidateCharacterDetail(id);
    if (currentCharacterId.value !== id) return;
    const regexStore = useRegexScriptsStore();
    await regexStore.ensureRegexScriptsLoaded();
    const detail = await fetchCharacterDetail(id);
    if (currentCharacterId.value !== id || !detail || detail.id !== id) return;
    const selected = characters.value.find((c) => c.id === id);
    const cardScripts = collectCardScripts(detail?.data_raw as Record<string, unknown> | undefined);
    const next = await hashRegexScripts(
      mergedRegexScripts(regexStore.regexScripts, selected?.regex_scripts ?? []),
      cardScripts,
    );
    if (currentCharacterId.value !== id || characterDetails.get(id) !== detail) return;
    currentScriptHash.value = next;
    scriptSnapshotReady.value = regexStore.regexScriptsLoaded;
    scriptAuthVersion.value += 1;
  }

  function isCharacterScriptAuthorized(characterId: string, scriptHash: string): boolean {
    if (!scriptSnapshotReady.value || characterId !== currentCharacterId.value || scriptHash !== currentScriptHash.value) return false;
    const generation = characterDetails.get(characterId)?.script_authorization_generation;
    return validScriptGeneration(generation) && scriptAuthorizationStore.isAuthorized(characterId, scriptHash, generation);
  }

  /**
   * 写入报告可精确列出已替换的角色。缺少报告时，同步暂停执行，重取详情逐一核对。
   * 空数组明确表示未替换，不能当成缺失报告。校验失败保留原台账并保持暂停。
   */
  async function resetImportedScriptAuthorizations(ids?: string[]): Promise<void> {
    const reported = Array.isArray(ids) && ids.every(id => typeof id === 'string' && id.length > 0);
    const current = currentCharacterId.value;
    const grants = scriptAuthorizationStore.list();
    const affected = new Set(reported ? ids : [
      ...characterDetails.keys(), ...detailInflight.keys(), ...attempts.keys(),
      ...grants.map(row => row.characterId), ...(current ? [current] : []),
    ]);
    if (!affected.size) return;
    for (const id of affected) invalidateCharacterDetail(id);
    if (reported) scriptAuthorizationStore.revokeMany(affected);
    publishScriptAuthorizations();
    if (current && affected.has(current)) await refreshCharacterScripts(current);
    if (reported) return;
    // 缺失报告时仅复核已授权的其余角色，避免一次并发拉取整库。
    for (const row of grants) {
      if (row.characterId !== current) await fetchCharacterDetail(row.characterId);
    }
  }

  const savingCharacters = new Set<string>();
  /** 更新角色名称/提示词/开场白/标签，并同步本地列表 */
  async function updateCharacterPrompt(
    id: string,
    patch: {
      chara_name?: string;
      description?: string;
      first_mes?: string;
      alternate_greetings?: string[];
      tags?: string[];
    },
  ): Promise<void> {
    if (savingCharacters.has(id)) throw new Error('这张角色卡正在保存，请稍后再试。');
    savingCharacters.add(id);
    try {
      const updated = await api.updateCharacter(id, patch);
      if (updated?.id !== id) throw new Error('返回的角色已变化，请重新打开档案。');
      const record = characters.value.find(c => c.id === id);
      if (record) {
        record.chara_name = updated.chara_name;
        record.description = updated.description;
        record.data_raw = updated.data_raw;
        if (updated.first_mes !== undefined || patch.first_mes !== undefined) record.first_mes = updated.first_mes ?? '';
        if (updated.alternate_greetings !== undefined || patch.alternate_greetings !== undefined) {
          record.alternate_greetings = updated.alternate_greetings ?? [];
        }
        if (updated.tags !== undefined || patch.tags !== undefined) record.tags = updated.tags;
      }
      await refreshCharacterScripts(id);
    } finally {
      savingCharacters.delete(id);
    }
  }

  /** 复制角色卡（含头像与设定）并刷新角色列表 */
  async function duplicateCharacter(id: string): Promise<api.CharacterRecord> {
    const created = await api.duplicateCharacter(id);
    await loadCharacters(false);
    return created;
  }

  /** 角色搜索框写入(组件只读 + action 写入;纯 UI 草稿,无持久化)。 */
  function setSearchQuery(query: string): void {
    searchQuery.value = query;
  }

  return {
    characters,
    currentCharacterId,
    searchQuery,
    setSearchQuery,
    currentScriptHash,
    scriptAuthorizations,
    currentCharacter,
    currentGreetings,
    currentCharacterName,
    currentScriptAuthorized,
    importedScriptCheckPending,
    filteredCharacters,
    loadCharacters,
    retryDataLoad,
    selectCharacter,
    uploadCharacter,
    deleteCharacter,
    authorizeCurrentCharacterScripts,
    revokeCharacterScripts,
    isCharacterScriptAuthorized,
    refreshCharacterScripts,
    resetImportedScriptAuthorizations,
    updateCharacterPrompt,
    duplicateCharacter,
    fetchCharacterDetail,
  };
});
