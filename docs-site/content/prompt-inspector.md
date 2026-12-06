---
title: 请求透视镜与四协议直连
section: 指南
order: 3
description: 用顶栏请求透视镜排查预设拼接与世界书命中，以及 OpenAI / Responses / Claude / Gemini 四协议原生接入说明。
---

# 请求透视镜与四协议直连指南

调预设、写世界书或排查公益站报错时，最怕「不知道到底发了什么给模型」。森屿酒馆在聊天顶栏内置了 **「透视（Prompt Inspector）」** 一键直达入口。

## 一、使用请求透视镜（Prompt Inspector）

1. 在聊天窗口右上角直接点击 **「透视」**（窄屏与手机端在顶栏 **`⋯ → 请求透视镜`** 中）。
2. 顶部数字条即时显示：**当前模式（ST 预设 / 分层提示词）、总消息块数、估算总 Token、世界书命中数与总字符数**。
3. 三个分签各有用途：
   - **消息拼接树**：按真实发送顺序逐块查看每条 `system` / `user` / `assistant` 的来源标签、插入深度（`@D`）与单块 Token，支持按关键词与角色筛选。
   - **世界书与诊断**：汇总角色分布、本次命中的世界书条目清单，以及提示词健康告警。
   - **脱敏 JSON 快照**：一键复制完整请求结构，**内置递归脱敏**（自动将所有 `api_key`、`authorization`、`sk-...`、`AIza...`、`Bearer ...` 替换为 `[REDACTED]`），可放心发到群里或 GitHub Issue 问诊。

## 二、四大 LLM 原生接口方言

在 **「设置 → 连接与模型 → 连接配置」** 中可为每条连接单独选择方言，所有方言共享相同的重试退避、假流式 600s 长超时与备用镜像故障转移能力：

| 接口方言 | 端点路径约定 | 鉴权方式 | 典型场景 |
| --- | --- | --- | --- |
| **OpenAI Chat Completions** | `{base}/chat/completions` | `Authorization: Bearer` | 绝大多数公益站、DeepSeek、OpenRouter、硅基流动等 |
| **OpenAI Responses** | `{base}/responses` | `Authorization: Bearer` | OpenAI 新版推理模型及支持 Responses 的网关 |
| **Anthropic Messages** | `{base}/v1/messages` | `x-api-key` + `anthropic-version` | Claude 官方与原生 Anthropic 反代（自动附加前缀缓存断点） |
| **Google Gemini 原生** | `{base}/v1beta/models/{model}:streamGenerateContent?alt=sse` | `x-goog-api-key` | Google AI Studio / Gemini 原生反代（支持思考分片、多模态 `inlineData` 与缓存统计） |

### Google Gemini 原生配置示例

```text
接口方言：Google Gemini 原生
Base URL：https://generativelanguage.googleapis.com
API Key：你的 AIza... 密钥（通过 x-goog-api-key 请求头发送，不拼接在 URL 日志中）
模型名：gemini-2.5-pro 或 gemini-2.5-flash（可点「刷新模型」自动拉取）
```
