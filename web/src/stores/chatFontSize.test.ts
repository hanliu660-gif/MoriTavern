// @vitest-environment happy-dom
// 正文文字大小偏好（uiPrefs + theme-boot.js 首帧注入）回归单测
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { beforeEach, describe, expect, it } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import {
  CHAT_FONT_SIZE_KEY,
  CHAT_FONT_SIZE_MAX,
  CHAT_FONT_SIZE_MIN,
  chatFontSizeToRem,
  normalizeChatFontSize,
  useUiPrefsStore,
} from './uiPrefs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const THEME_BOOT_PATH = path.resolve(HERE, '../../public/theme-boot.js');

describe('正文文字大小偏好（chatFontSize）与首帧引导', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.style.removeProperty('--chat-font-size');
    setActivePinia(createPinia());
  });

  it('normalizeChatFontSize 正确收敛边界与空值，并按 16px 根字号换算 rem', () => {
    expect(normalizeChatFontSize(null)).toBeNull();
    expect(normalizeChatFontSize('')).toBeNull();
    expect(normalizeChatFontSize('abc')).toBeNull();
    expect(normalizeChatFontSize(8)).toBe(CHAT_FONT_SIZE_MIN);
    expect(normalizeChatFontSize(36)).toBe(CHAT_FONT_SIZE_MAX);
    expect(normalizeChatFontSize(17.6)).toBe(18);
    expect(chatFontSizeToRem(16)).toBe('1rem');
    expect(chatFontSizeToRem(18)).toBe('1.125rem');
    expect(chatFontSizeToRem(14)).toBe('0.875rem');
  });

  it('setChatFontSize 同步更新 :root --chat-font-size 与 localStorage，恢复默认时清空', () => {
    const uiPrefs = useUiPrefsStore();
    expect(uiPrefs.chatFontSize).toBeNull();
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('');

    uiPrefs.setChatFontSize(18);
    expect(uiPrefs.chatFontSize).toBe(18);
    expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBe('18');
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('1.125rem');

    uiPrefs.setChatFontSize(99);
    expect(uiPrefs.chatFontSize).toBe(CHAT_FONT_SIZE_MAX);
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('1.5rem');

    uiPrefs.setChatFontSize(null);
    expect(uiPrefs.chatFontSize).toBeNull();
    expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBeNull();
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('');
  });

  it('theme-boot.js 冷启动按 kedai.chat-font-size.v1 首帧写入 --chat-font-size，非法值静默忽略', () => {
    const bootCode = fs.readFileSync(THEME_BOOT_PATH, 'utf8');

    localStorage.setItem(CHAT_FONT_SIZE_KEY, '20');
    new Function(bootCode)();
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('1.25rem');

    document.documentElement.style.removeProperty('--chat-font-size');
    localStorage.setItem(CHAT_FONT_SIZE_KEY, '999');
    new Function(bootCode)();
    expect(document.documentElement.style.getPropertyValue('--chat-font-size')).toBe('');
  });
});
