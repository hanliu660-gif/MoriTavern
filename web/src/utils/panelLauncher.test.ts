// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { findPanelLauncher } from './tavernScriptDetect';

afterEach(() => {
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function launcher(label: string, shadow = true) {
  const host = document.body.appendChild(document.createElement('div'));
  const root = shadow ? host.attachShadow({ mode: 'open' }) : host;
  const button = root.appendChild(document.createElement('button'));
  button.type = 'button';
  button.className = 'floating-ball';
  button.style.position = 'fixed';
  button.setAttribute('aria-label', label);
  vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 10, 56, 56));
  return button;
}

it('识别开放影子树或普通文档里唯一明确的控制台悬浮入口', () => {
  const button = launcher('星图控制台（Alt+G）');
  expect(findPanelLauncher(document)).toBe(button);
  button.remove();
  const plain = launcher('打开设置面板', false);
  expect(findPanelLauncher(document)).toBe(plain);
  plain.setAttribute('aria-label', '打开菜单');
  expect(findPanelLauncher(document)).toBe(plain);
  plain.setAttribute('aria-expanded', 'true');
  expect(findPanelLauncher(document)).toBeNull();
});

it('多个入口、隐藏或禁用、表单和普通操作都不代点', () => {
  const button = launcher('星图控制台');
  const other = launcher('发送', false);
  expect(findPanelLauncher(document)).toBeNull();
  other.remove();
  for (const label of ['执行', '删除控制台', '发送到面板', '提交设置', '']) {
    button.setAttribute('aria-label', label);
    expect(findPanelLauncher(document)).toBeNull();
  }
  button.setAttribute('aria-label', '控制台');
  button.disabled = true;
  expect(findPanelLauncher(document)).toBeNull();
  button.disabled = false;
  button.hidden = true;
  expect(findPanelLauncher(document)).toBeNull();
  button.hidden = false;
  button.type = 'submit';
  expect(findPanelLauncher(document)).toBeNull();
});
