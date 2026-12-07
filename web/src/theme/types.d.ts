// 主题声明纯类型定义（供 theme/registry.ts 与 theme/builtin.ts 共用，消除二者双向类型循环）。
export interface ThemeFontFace {
  family: string;
  /** 完整 src 值,如 `url("/fonts/x.woff2") format("woff2")` */
  src: string;
  weight?: string;
  style?: string;
  display?: string;
}

export interface ThemeDefinition {
  id: string;
  name: string;
  description?: string;
  /** CSS 自定义属性覆盖;键必须匹配 --* */
  tokens?: Record<string, string>;
  /** 应用到 <html> 的单个 class(可选) */
  className?: string;
  /** 插件自带的 @font-face 声明(可选) */
  fonts?: ThemeFontFace[];
  /** 插件作用域 CSS;请自行以 [data-theme="<id>"] 开头,避免污染其它主题 */
  css?: string;
  /** 按需加载主题资源(CSS/字体 chunk);只在首次激活时调用一次 */
  load?: () => Promise<unknown>;
}
