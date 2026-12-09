// characterHubModules.test.ts — Character Hub API、时长追踪与四页签组件基础导入断言
import { describe, expect, it } from 'vitest';
import * as characterHubApi from '../../api/characterHub';
import { usePlaytimeTracker } from '../../composables/usePlaytimeTracker';
import CharacterOverviewTab from './CharacterOverviewTab.vue';
import CharacterPersonaTab from './CharacterPersonaTab.vue';
import CharacterStatsTab from './CharacterStatsTab.vue';
import CharacterWorldBookTab from './CharacterWorldBookTab.vue';

describe('Character Hub 模块导出与组件定义', () => {
  it('API 与时长追踪 composable 导出完整', () => {
    expect(typeof characterHubApi.getCharacterOverview).toBe('function');
    expect(typeof characterHubApi.recordCharacterPlaytime).toBe('function');
    expect(typeof characterHubApi.duplicateCharacter).toBe('function');
    expect(typeof characterHubApi.downloadCharacterPng).toBe('function');
    expect(typeof usePlaytimeTracker).toBe('function');
  });

  it('四张角色档案页签 SFC 均可正常加载', () => {
    expect(CharacterOverviewTab).toBeTruthy();
    expect(CharacterPersonaTab).toBeTruthy();
    expect(CharacterStatsTab).toBeTruthy();
    expect(CharacterWorldBookTab).toBeTruthy();
  });
});
