---
title: 多端同步与自建 MoriSync
section: Agent 与架构
order: 6
description: 使用局域网配对码直连、WebDAV 端到端加密或 1 分钟 Docker 自建零知识 MoriSync 服务端，在 Windows 与 Android 之间安全同步角色卡、聊天记录与世界书。
---

# 多端同步与自建 MoriSync 服务端

森屿酒馆提供 **3 种纯本地优先、绝不强制云账号** 的跨设备同步方式，所有方式均永久排除本机 API Key 与敏感配置（`settings.json`），你可以按自己的环境自由选择。

## 一、三种同步方式对比

| 同步方式 | 是否需要服务器 | 加密与安全 | 适用场景 |
| --- | --- | --- | --- |
| **同 Wi-Fi 局域网直连** | 不需要 | 配对码一次性校验，局域网点对点直传 | 电脑与手机在家中同一路由器下高速同步 |
| **WebDAV 端到端加密** | 复用坚果云 / Alist / NAS | 客户端本地加密为 `MORIENC1` 密文后再上传 | 已有现成网盘或 NAS，希望随时公网漫游 |
| **自建 MoriSync Server** | 轻量 VPS / NAS / 树莓派 | 零知识 E2EE，服务端强制拒收明文 | 最快最省心，支持亲友邀请码与配额管控 |

> **双向增量合并 vs 单向镜像对齐**：默认采用安全的「双向增量合并（只增不删）」；高级模式下可选择「单向镜像对齐（同步删减项）」，覆盖远端或本地前会自动落盘带时间戳的本地快照。

## 二、MoriSync 的零知识安全承诺

- **纯密文存储**：服务端强制校验 `MORIENC1` 端到端加密容器头，拒绝接收任何明文快照或明文图片；服务器管理员在数学上**无法解密**你的角色卡、聊天记录、世界书、记忆表格或图片。
- **零个人隐私（Zero-PII）**：账号仅需自定义用户名与本地派生主密码，**不收集邮箱、手机号、QQ/微信号，也不在数据库记录用户 IP**。
- **无远程锁定**：同步完全可选，即使服务器关机或配额用满，本地客户端依旧 100% 离线可用。

## 三、1 分钟 Docker 自建 MoriSync Server

在仓库根目录进入 `sync-server` 目录直接启动：

```bash
git clone https://github.com/hanliu660-gif/MoriTavern.git
cd MoriTavern/sync-server
docker compose up -d --build
```

配合 Nginx 挂载到 HTTPS 路径（例如 `https://your-domain.example/sync/`）：

```nginx
location ^~ /sync/ {
    proxy_pass http://127.0.0.1:8787/;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    client_max_body_size 25M;
}
```

## 四、常用管理员命令（邀请码与防爆盘配额）

```bash
# 生成邀请码（可自定义单账号配额、可用次数与备注）
docker exec mori-sync mori-sync-server invite --quota 200M --uses 5 --note "亲友码"

# 查看现有邀请码
docker exec mori-sync mori-sync-server invites

# 调整指定用户配额
docker exec mori-sync mori-sync-server quota alice 500M

# 查看各账号空间占用（仅见用户名与密文字节数，零明文）
docker exec mori-sync mori-sync-server users
```

## 五、2 分钟无痛换服务器搬家

所有服务端持久化数据完全自包含于单个目录 `/data/mori-sync/`（含 `sync.db`、`blobs/`、`jwt.secret`）：

1. 在新服务器安装 Docker 并同步 `/data/mori-sync/`（例如 `rsync -avz /data/mori-sync/ new-server:/data/mori-sync/`）；
2. 在新服务器执行 `docker compose up -d` 并配置好相同域名的 HTTPS 反代；
3. 将域名 DNS A/AAAA 记录切到新服务器 IP——**老客户端无需更新、无需重登、无需重传即可无缝续用**。
