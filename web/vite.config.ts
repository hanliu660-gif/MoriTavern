import vm from 'node:vm';
import { defineConfig, transformWithEsbuild, type Plugin } from 'vite';
import vue from '@vitejs/plugin-vue';
import tailwindcss from '@tailwindcss/vite';

/**
 * 生产构建优化插件（仅 `apply: 'build'`，不影响 dev 与 vitest 源码锚点测试）：
 * 1. 为 `js-yaml` v5 顶层无副作用的 Schema / Tag / RegExp / Presenter 构造补充 `/* @__PURE__ *\/` 注解，
 *    让 Rollup 树摇移除未使用的 `dump` / `present` / `YAML11_SCHEMA` / `JSON_SCHEMA` 序列化代码（仅保留 `load` + `CORE_SCHEMA`）。
 * 2. 对纯静态内联脚本文本模块做无重命名压缩（`minifyWhitespace` + `minifySyntax`，保留全部标识符），
 *    并在构建期用 `vm.Script` 校验生成 JS 语法合法，避免内联字符串以未压缩源码体积进入生产 chunk。
 */
function buildSizeOptimizePlugin(): Plugin {
  const inlineRawRe = /[\\/]src[\\/]sandbox[\\/](?:mvu-inline-engine|lodash-zod-shim)\.ts$/;
  const inlineTplRe = /[\\/]src[\\/]sandbox[\\/](?:tavern-compat-shim|boot[\\/](?:message-bus|outbound-hook|jquery-window|jquery-methods)|th-runtime[\\/](?:chat-worldbook|dom-viewport|globals-util|ecosystem))\.ts$/;
  const inlineSlotTplRe = /[\\/]src[\\/]sandbox[\\/](?:boot[\\/](?:mvu-tavern|runtime-compat|jquery-core|shared-bridge)|th-runtime[\\/](?:variables|events))\.ts$/;
  const inlineKeepIdentSlotRe = /[\\/]src[\\/]sandbox[\\/]th-runtime[\\/]index\.ts$/;
  const pureJsYamlRe = /(?<==\s*)(?:defineScalarTag|defineSequenceTag|defineMappingTag|new Schema|new RegExp|YAML11_SCHEMA\.withTags|Symbol)\(/g;
  const pureRulesRe = /Object\.keys\(DEFAULT_SCALAR_STYLE_RULES\)\.map\([^\r\n]+?\)(?=,)/g;
  const pureUnusedSchemaRe = /var (JSON_SCHEMA|YAML11_SCHEMA|DUMP_SCHEMA) = ([\s\S]*?^[\]}]\));/gm;

  async function minifyInlineJs(src: string): Promise<string> {
    // loader: 'js' 脚本模式下 esbuild 保留全部顶层声明名，仅安全压缩函数体内部局部变量与空白语法
    const min = await transformWithEsbuild(src, 'inline.js', {
      loader: 'js',
      minify: true,
      charset: 'utf8',
    });
    const out = min.code;
    new vm.Script(out);
    if (!out.includes('`') && !out.includes('${')) {
      return 'String.raw`' + out + '`';
    }
    return JSON.stringify(out);
  }

  async function minifySlotTemplate(rawTplBody: string, keepIdent = false): Promise<string> {
    const stmtSlots: string[] = [];
    const exprSlots: string[] = [];
    const withPlaceholders = rawTplBody
      .replace(/^[ \t]*\$\{([^{}]+)\}[ \t]*$/gm, (_m, expr: string) => {
        const idx = stmtSlots.push(expr) - 1;
        return keepIdent ? `try{__KD_STMT_${idx}__()}catch{}` : `function __KD_STMT_${idx}__(){}`;
      })
      .replace(/\$\{([^{}]+)\}/g, (_m, expr: string) => {
        const idx = exprSlots.push(expr) - 1;
        return `__KD_EXPR_${idx}__`;
      });
    const cooked = new vm.Script('`' + withPlaceholders + '`').runInContext(vm.createContext({})) as string;
    const min = await transformWithEsbuild(cooked, 'inline-slot.js', {
      loader: 'js',
      charset: 'utf8',
      ...(keepIdent ? { minifyWhitespace: true, minifySyntax: true, minifyIdentifiers: false } : { minify: true }),
    });
    new vm.Script(min.code);
    const escaped = min.code.replace(/\\/g, '\\\\').replace(/`/g, '\\`').replace(/\$\{/g, '\\${');
    const stmtRe = keepIdent ? /try\{__KD_STMT_(\d+)__\(\)\}catch\{\}/g : /function __KD_STMT_(\d+)__\(\)\{\}/g;
    for (let i = 0; i < stmtSlots.length; i++) {
      const tok = keepIdent ? `try{__KD_STMT_${i}__()}catch{}` : `function __KD_STMT_${i}__(){}`;
      if (!escaped.includes(tok)) {
        throw new Error(`minifySlotTemplate: stmt slot ${i} dropped during minification`);
      }
    }
    for (let i = 0; i < exprSlots.length; i++) {
      if (!escaped.includes(`__KD_EXPR_${i}__`)) {
        throw new Error(`minifySlotTemplate: expr slot ${i} dropped during minification`);
      }
    }
    const restored = escaped
      .replace(stmtRe, (_m, i: string) => `\n${'${' + stmtSlots[Number(i)] + '}'}\n`)
      .replace(/__KD_EXPR_(\d+)__/g, (_m, i: string) => '${' + exprSlots[Number(i)] + '}');
    return '`' + restored + '`';
  }

  return {
    name: 'moritavern-build-size-optimize',
    apply: 'build',
    async transform(code, id) {
      if (/[\\/]node_modules[\\/]js-yaml[\\/]dist[\\/]js-yaml\.mjs$/.test(id)) {
        const annotated = code
          .replace(pureUnusedSchemaRe, 'var $1 = /* @__PURE__ */ (() => $2)();')
          .replace(pureJsYamlRe, '/* @__PURE__ */ $&')
          .replace(pureRulesRe, '/* @__PURE__ */ (() => $&)()');
        return { code: annotated, map: null };
      }
      if (inlineRawRe.test(id) && code.includes('String.raw`')) {
        const parts: string[] = [];
        const re = /String\.raw`([\s\S]*?)`/g;
        let last = 0;
        let m: RegExpExecArray | null;
        while ((m = re.exec(code)) !== null) {
          parts.push(code.slice(last, m.index));
          parts.push(await minifyInlineJs(m[1]));
          last = m.index + m[0].length;
        }
        parts.push(code.slice(last));
        return { code: parts.join(''), map: null };
      }
      if (inlineTplRe.test(id) && !code.includes('${')) {
        const m = /(export const \w+(?:\s*:\s*string)?\s*=\s*|return\s+)(`[\s\S]*?`)(;[\r\n\s]*(?:\}[\r\n\s]*)?)$/.exec(code);
        if (m) {
          const cooked = new vm.Script(m[2]).runInContext(vm.createContext({})) as string;
          const packed = await minifyInlineJs(cooked);
          return { code: code.slice(0, m.index) + m[1] + packed + m[3], map: null };
        }
      }
      if (inlineSlotTplRe.test(id) || inlineKeepIdentSlotRe.test(id)) {
        const keepIdent = inlineKeepIdentSlotRe.test(id);
        const m = /(export const \w+(?:\s*:\s*string)?\s*=\s*|return\s+)`([\s\S]*)`(;[\r\n\s]*(?:\}[\r\n\s]*(?:export const \w+(?:\s*:\s*string)?\s*=\s*[^`]+;[\r\n\s]*)?)?)$/.exec(code);
        if (m) {
          const packed = await minifySlotTemplate(m[2], keepIdent);
          return { code: code.slice(0, m.index) + m[1] + packed + m[3], map: null };
        }
      }
      if (/[\\/]src[\\/]sandbox[\\/]boot-script\.ts$/.test(id)) {
        const packed = code.replace(/^[ \t]+(?=(?:const |let |var |if\(|for\(|document\.|addEventListener|send\(|window\.|\+\s*'|__s\.|__tag\.|__kdScriptBtnMap))/gm, '');
        return { code: packed, map: null };
      }
      return null;
    },
  };
}

// 前端开发服务器:API 请求代理到 Rust 后端(端口 3001 为硬契约)
export default defineConfig({
  plugins: [buildSizeOptimizePlugin(), vue(), tailwindcss()],
  esbuild: { charset: 'utf8' },
  server: {
    port: 5173,
    proxy: {
      '/api': { target: 'http://127.0.0.1:3001', changeOrigin: true }
    }
  },
  build: {
    outDir: 'dist',
    // 生产构建禁 sourcemap:防前端源码反编译(§8.3.2-T3);Vite 默认 false,此处显式固化防回归。
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          // 阅读页内嵌的纯文本资源。与 Volume 并行取得，样式仍在创建文档前同步写入。
          // 各主题材质与正文一起发布，不把带依赖的组件或 store 强行拼入资源包。
          const asset = id.replace(/\\/g, '/').split('/src/components/reader/')[1];
          if (asset === 'original/icons.svg?raw') return 'reader-icons';
          if (asset === 'original/style.css?inline' || asset === 'original/trial.css?inline') return 'reader-layout';
          if (asset === 'reader.css?inline' || asset === 'motion.css?inline' || asset === 'pageTurn.css?inline') return 'reader-overlays';
          if (id.includes('node_modules')) {
            // 插件编辑器专用。合并进初始 vendor 会让未打开工作台的读者也下载并解析 Acorn。
            if (/[\\/]node_modules[\\/]acorn[\\/]/.test(id)) return 'vendor-acorn';
            // 导出和备份只需要平台探测，避免它们把 HTML 解析器、清理器等整包提前加载。
            if (/[\\/]node_modules[\\/]@tauri-apps[\\/]/.test(id)) return 'vendor-native';
            if (/[\\/]node_modules[\\/]@fontsource[\\/]/.test(id)) return undefined;
            if (id.includes('markdown-it') || id.includes('sanitize-html')) return 'content-rendering';
            if (id.includes('js-yaml')) return undefined;
            if (id.includes('vue') || id.includes('pinia')) return 'vue-vendor';
            return 'vendor';
          }
          // 应用代码不设 manualChunks(2026-09-17 P-8 修复):改用 Rollup 默认分块。
          // 原实现在此把 SettingsHub/SettingsModal 等弹窗组件强制归组。但每个弹窗组件都
          // 静态 import 了 store.ts(顶层实例化全部子 store)/api/composable,这些模块
          // **同时被首屏入口引用**;强制归组把它们一并拖进 modal-* chunk,于是 index.js
          // 出现对 modal-* 的静态边 → index.html 发出 modulepreload → 首屏白拉弹窗实现。
          // 实测:仅删 SettingsHub/SettingsModal 两条会把耦合原样搬到 modal-worldbooks
          // (25.9 KB → 191 KB,比原 modal-settings 更大),故此处归组必须整体去掉。
          // 去掉后 Rollup 把入口共享模块并入 index chunk,弹窗实现留在各自的异步 chunk,
          // modals.ts 的动态 import() 懒加载语义天然保持(首屏预载实测已无 modal-*)。
          if (/[\\/]src[\\/]sandbox[\\/](?:mvu-inline-engine|tavern-compat-shim)\.ts$/.test(id)) {
            return 'content-rendering';
          }
          return undefined;
        }
      }
    }
  }
});
