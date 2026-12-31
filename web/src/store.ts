// 酒馆全局状态门面。子域共享同一组响应式状态，动作由所属模块提供。
import { defineStore, storeToRefs } from 'pinia';
import { useChatStore } from './stores/chat';
import { useCharacterStore } from './stores/character';
import { useModelConnStore } from './stores/modelConn';
import { useGenSettingsStore } from './stores/genSettings';
import { useUiPrefsStore } from './stores/uiPrefs';
import { useResourcesStore } from './stores/resources';
import { useRegexScriptsStore } from './stores/regexScripts';

// 类型别名:保持 store 对外的类型导出(AgentActivity / UiMessage)不变
export const useAppStore = defineStore('app', () => {
  const chat = useChatStore();
  const character = useCharacterStore();
  const modelConn = useModelConnStore();
  const genSettings = useGenSettingsStore();
  const uiPrefs = useUiPrefsStore();
  const resources = useResourcesStore();
  const regexScriptsStore = useRegexScriptsStore();

  return {
    // ===== 状态与派生(storeToRefs 转发,读写穿透到子 store 同一响应式源) =====
    ...storeToRefs(character),
    ...storeToRefs(chat),
    ...storeToRefs(modelConn),
    ...storeToRefs(genSettings),
    ...storeToRefs(uiPrefs),
    ...storeToRefs(resources),
    // 全局正则库(IMPHUB ⑥)
    ...storeToRefs(regexScriptsStore),

    // ===== 动作(函数引用转发) =====
    // 角色
    loadCharacters: character.loadCharacters,
    retryDataLoad: character.retryDataLoad,
    selectCharacter: character.selectCharacter,
    setSearchQuery: character.setSearchQuery,
    uploadCharacter: character.uploadCharacter,
    deleteCharacter: character.deleteCharacter,
    authorizeCurrentCharacterScripts: character.authorizeCurrentCharacterScripts,
    revokeCharacterScripts: character.revokeCharacterScripts,
    isCharacterScriptAuthorized: character.isCharacterScriptAuthorized,
    resetImportedScriptAuthorizations: character.resetImportedScriptAuthorizations,
    refreshCharacterScripts: character.refreshCharacterScripts,
    updateCharacterPrompt: character.updateCharacterPrompt,
    duplicateCharacter: character.duplicateCharacter,
    fetchCharacterDetail: character.fetchCharacterDetail,
    // 会话与消息
    beginCharacterSelection: chat.beginCharacterSelection,
    finishCharacterSelection: chat.finishCharacterSelection,
    loadSessions: chat.loadSessions,
    newSession: chat.newSession,
    switchGreeting: chat.switchGreeting,
    switchSession: chat.switchSession,
    loadHistory: chat.loadHistory,
    loadTokenTotals: chat.loadTokenTotals,
    updateContextTokens: chat.updateContextTokens,
    replaceMvuVariables: chat.replaceMvuVariables,
    sendMessage: chat.sendMessage,
    triggerGroupReply: chat.triggerGroupReply,
    startStream: chat.startStream,
    onSseEvent: chat.onSseEvent,
    clearEventLog: chat.clearEventLog,
    setAgentMode: chat.setAgentMode,
    stop: chat.stop,
    abortActiveStream: chat.abortActiveStream,
    abortForCharacterSwitch: chat.abortForCharacterSwitch,
    /** 关闭发送/生成失败条(SENDFIX-1) */
    dismissLastError: chat.dismissLastError,
    removeMessage: chat.removeMessage,
    updateMessage: chat.updateMessage,
    setMessageGeneratedImages: chat.setMessageGeneratedImages,
    resendMessage: chat.resendMessage,
    regenerateMessage: chat.regenerateMessage,
    continueMessage: chat.continueMessage,
    forkFromMessage: chat.forkFromMessage,
    renameSession: chat.renameSession,
    deleteSession: chat.deleteSession,
    swipeMessage: chat.swipeMessage,
    clearCurrentChat: chat.clearCurrentChat,
    exportCurrentChat: chat.exportCurrentChat,
    compactCurrentChat: chat.compactCurrentChat,
    clearCurrentCompaction: chat.clearCurrentCompaction,
    // 模型与连接
    testConnection: modelConn.testConnection,
    loadModel: modelConn.loadModel,
    loadModels: modelConn.loadModels,
    setModels: modelConn.setModels,
    switchModel: modelConn.switchModel,
    // 运行期设置 / 提示词注入 / 执行流程
    loadSettings: genSettings.loadSettings,
    saveSettings: genSettings.saveSettings,
    saveSettingsAndRead: genSettings.saveSettingsAndRead,
    queueSettingsSave: genSettings.queueSettingsSave,
    loadPromptInject: genSettings.loadPromptInject,
    applyPromptInjectConfig: genSettings.applyPromptInjectConfig,
    activateDefaultPreset: genSettings.activateDefaultPreset,
    // 全局正则库(IMPHUB ⑥) + 当前生效 ST 预设专属正则
    loadRegexScripts: regexScriptsStore.loadRegexScripts,
    loadPresetRegexScripts: regexScriptsStore.loadPresetRegexScripts,
    ensureRegexScriptsLoaded: regexScriptsStore.ensureRegexScriptsLoaded,
    saveRegexScripts: regexScriptsStore.saveRegexScripts,
    // 界面偏好(渲染开关按角色记忆等动作)
    syncRenderHtmlToCurrent: uiPrefs.syncRenderHtmlToCurrent,
    setRenderHtml: uiPrefs.setRenderHtml,
    toggleRenderHtml: uiPrefs.toggleRenderHtml,
    removeRenderHtmlOverride: uiPrefs.removeRenderHtmlOverride,
    togglePinCharacter: uiPrefs.togglePinCharacter,
    removePinnedCharacter: uiPrefs.removePinnedCharacter,
    setCharacterSortMode: uiPrefs.setCharacterSortMode,
    setReasoningEffort: uiPrefs.setReasoningEffort,
    cycleReasoningEffort: uiPrefs.cycleReasoningEffort,
    setHtmlRenderDepth: uiPrefs.setHtmlRenderDepth,
    setNotifyOnBackgroundReply: uiPrefs.setNotifyOnBackgroundReply,
    setChatLayoutStyle: uiPrefs.setChatLayoutStyle,
    setChatFontSize: uiPrefs.setChatFontSize,
    // 设置二级项定位(新手教程「带我去设置」:打开综合设置并落到指定分区/独立面板)与子面板返回原位
    openPanelFromSettings: uiPrefs.openPanelFromSettings,
    cancelSettingsReturn: uiPrefs.cancelSettingsReturn,
    consumeSettingsRestore: uiPrefs.consumeSettingsRestore,
    openSettingsIndex: uiPrefs.openSettingsIndex,
    requestSettingsClose: uiPrefs.requestSettingsClose,
    openSettingsAt: uiPrefs.openSettingsAt,
    openSettingsPanel: uiPrefs.openSettingsPanel,
    clearSettingsNav: uiPrefs.clearSettingsNav,
    // Agent 面板开合(自动展开一次 + 用户主动收起后不再打扰)
    openImageGallery: uiPrefs.openImageGallery,
    closeImageGallery: uiPrefs.closeImageGallery,
    openBranchTree: uiPrefs.openBranchTree,
    closeBranchTree: uiPrefs.closeBranchTree,
    openBookshelf: uiPrefs.openBookshelf,
    closeBookshelf: uiPrefs.closeBookshelf,
    cancelExit: uiPrefs.cancelExit,
    openCharacterHub: uiPrefs.openCharacterHub,
    closeCharacterHub: uiPrefs.closeCharacterHub,
    openGroupChat: uiPrefs.openGroupChat,
    closeGroupChat: uiPrefs.closeGroupChat,
    openPhoneSim: uiPrefs.openPhoneSim,
    closePhoneSim: uiPrefs.closePhoneSim,
    openMemory: uiPrefs.openMemory,
    openOptimize: uiPrefs.openOptimize,
    openAgentPanel: uiPrefs.openAgentPanel,
    openToolAuthorization: uiPrefs.openToolAuthorization,
    collapseAgentPanel: uiPrefs.collapseAgentPanel,
    hideAgentPanel: uiPrefs.hideAgentPanel,
    toggleAgentPanel: uiPrefs.toggleAgentPanel,
    autoOpenAgentPanel: uiPrefs.autoOpenAgentPanel,
    resetAgentPanelAutoSuppress: uiPrefs.resetAgentPanelAutoSuppress,
    // 双库分叉提示(DB-7:启动期检测到「另一套库也有用户数据」时置位/关闭)
    setSplitDataDirs: uiPrefs.setSplitDataDirs,
    dismissSplitDataDirs: uiPrefs.dismissSplitDataDirs,
    // 世界书
    loadWorldBooks: resources.loadWorldBooks,
    uploadWorldBook: resources.uploadWorldBook,
    updateWorldBook: resources.updateWorldBook,
    deleteWorldBook: resources.deleteWorldBook,
    // 快速回复(阶段四 4b)
    loadQuickReplies: resources.loadQuickReplies,
    applyQuickReplies: resources.applyQuickReplies,
    // 音频播放器(阶段五 5a)
    loadAudio: resources.loadAudio,
    saveAudioSettings: resources.saveAudioSettings,
    saveAudioPlaylist: resources.saveAudioPlaylist,
  };
});
