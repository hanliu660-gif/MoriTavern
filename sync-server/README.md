# MoriSync Server（MoriTavern 零知识端到端加密自建同步服务端）

本目录是 **MoriTavern（森屿酒馆）** 的官方零知识多端同步服务端，可用 Docker 部署到 VPS、NAS 或树莓派。森屿自有部分采用 [MITNC-1.0（MIT + NO CLAUDE）](LICENSE)。上游与第三方代码保留各自许可。

## 零知识安全承诺
- **纯密文存储**：服务端强制校验 `MORIENC1` 端到端加密容器头，拒绝接收任何明文快照或明文图片；服务端与管理员在数学上**无法解密**任何角色卡、聊天记录、世界书、记忆或图片。
- **零个人隐私（Zero-PII）**：账号仅需自定义用户名与本地派生主密码，**不收集邮箱、手机号、QQ/微信号，也不在数据库记录用户 IP**。
- **严禁上传 API Key**：客户端同步白名单永久排除 `settings.json` 与一切本地密钥。
- **无远程锁定**：同步服务完全可选，即使服务器离线或配额已满，本地 MoriTavern 客户端仍 100% 正常离线使用。

## 1 分钟 Docker 自建

```bash
cd sync-server
docker compose up -d --build
```

配合 Nginx 反代（例如挂载到 `https://your-domain.example/sync/`）：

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

## 常用管理员命令（防爆盘配额管理）

```bash
# 生成邀请码（可自定义单账号配额、可用次数与备注）
docker exec mori-sync mori-sync-server invite --quota 200M --uses 5 --note "亲友码"

# 查看邀请码
docker exec mori-sync mori-sync-server invites

# 调整指定用户配额
docker exec mori-sync mori-sync-server quota alice 500M

# 查看各账号空间占用（仅见用户名与密文字节数，零明文）
docker exec mori-sync mori-sync-server users
```

## 2 分钟无痛换机 / 换服务器搬家

所有持久化数据完全自包含于单个目录 `/data/mori-sync/`（含 `sync.db`、`blobs/`、`jwt.secret`）：

1. 在新服务器安装 Docker 并同步 `/data/mori-sync/`（`rsync -avz /data/mori-sync/ new-server:/data/mori-sync/`）；
2. 在新服务器启动 `docker compose up -d` 并配置好相同域名的 HTTPS 反代；
3. 将域名 DNS A/AAAA 记录切到新服务器 IP——**老客户端无需更新、无需重登、无需重传即可无缝续用**！
