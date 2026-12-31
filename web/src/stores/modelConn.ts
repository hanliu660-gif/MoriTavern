// 模型与后端连接 store:连接状态、当前模型、模型列表、连接测试与模型切换。
// 从 store.ts 按领域拆分;被 genSettings(loadSettings/saveSettings 回填 model)在动作运行时引用,
// 本 store 不反向引用其他 store,保持单向依赖。
import { defineStore } from 'pinia';
import { ref } from 'vue';
import * as api from '../api';

export const useModelConnStore = defineStore('app.modelConn', () => {
  // ===== 状态 =====
  const connStatus = ref<'ok' | 'fail' | 'unknown'>('unknown');
  const connMessage = ref('');
  const model = ref('');
  const models = ref<string[]>([]);

  // ===== 动作 =====
  let probe = 0;
  async function testConnection(): Promise<void> {
    const ticket = ++probe;
    try {
      const res = await api.testConnect();
      if (ticket !== probe) return;
      connStatus.value = res.ok ? 'ok' : 'fail';
      connMessage.value = res.message;
      // 连接测试返回的模型列表顺带填充 models(输入栏模型下拉数据源)
      if (res.models?.length) models.value = res.models;
    } catch (e) {
      if (ticket !== probe) return;
      connStatus.value = 'fail';
      connMessage.value = (e as Error).message;
    }
  }

  // 启动预取、重开连接页和即时切换可能交错。慢查询不能覆盖后来的选择。
  let modelVersion = 0;
  async function loadModel(): Promise<boolean> {
    const version = ++modelVersion;
    try {
      const value = await api.getModel();
      if (version === modelVersion) model.value = value;
      return true;
    } catch {
      return false;
    }
  }

  async function loadModels(): Promise<void> {
    try {
      models.value = await api.listModels();
    } catch {
      /* 忽略 */
    }
  }

  function setModels(list: string[]): void {
    // 保存连接时清空旧列表，同时让上一个目标的在途检测失效。
    if (!list.length) {
      ++probe;
      connStatus.value = 'unknown';
      connMessage.value = '';
    }
    models.value = [...list];
  }

  async function switchModel(m: string): Promise<boolean> {
    const res = await api.switchModel(m);
    modelVersion++;
    model.value = res.model;
    return res.changed;
  }

  return {
    connStatus,
    connMessage,
    model,
    models,
    testConnection,
    loadModel,
    loadModels,
    setModels,
    switchModel,
  };
});
