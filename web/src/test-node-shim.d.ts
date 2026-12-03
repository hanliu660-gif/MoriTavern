// 测试专用最小类型声明:本仓不安装 @types/node(功能源码不需要),
// 样式契约与沙箱 VM 测试在此集中声明所需的最小 node:* API。
declare module 'node:fs' {
  export function readFileSync(path: string | URL, encoding: 'utf8'): string;
  export function existsSync(path: string | URL): boolean;
}

declare module 'node:path' {
  export function resolve(...parts: string[]): string;
}

declare const process: { cwd(): string };

declare module 'node:crypto' {
  export interface Hash {
    update(data: string, encoding?: string): Hash;
    digest(encoding?: string): string;
  }
  export function createHash(algorithm: string): Hash;
}

declare module 'node:vm' {
  export interface Context {
    [key: string]: unknown;
  }
  export function createContext(contextObject?: Context): Context;
  export function runInContext(
    code: string,
    contextifiedObject: Context,
    options?: { timeout?: number },
  ): unknown;
  export class Script {
    constructor(code: string);
    runInContext(contextifiedObject: Context, options?: { timeout?: number }): unknown;
  }
  export default { createContext, runInContext, Script };
}
