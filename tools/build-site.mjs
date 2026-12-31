#!/usr/bin/env node
// 生成可直接部署的静态目录，不连接发布服务器。
await import('./build-site-frame.mjs');
await import('./build-docs.mjs');
await import('./check-site.mjs');
