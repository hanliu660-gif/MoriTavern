// slash 命令 API:GET /api/slash/commands(前端输入框联想数据源) + POST /api/sessions/:id/slash(STscript 后端求值)
import { request } from './client';
import type { SlashCommandMeta } from './types';
import type { SlashExecResult } from '../utils/tavernRuntimeTypes';

/** 读取内置 slash 命令清单(name/description/params) */
export async function listSlashCommands(): Promise<SlashCommandMeta[]> {
  const data = await request<{ commands: SlashCommandMeta[] }>('/slash/commands');
  return data.commands;
}

/** 在指定会话上下文内执行后端 STscript（变量读写、控制流、管道求值） */
export async function executeSessionSlash(
  sessionId: string,
  script: string,
  pipe?: string,
): Promise<SlashExecResult> {
  const body: { script: string; pipe?: string } = { script };
  if (pipe !== undefined) body.pipe = pipe;
  return request<SlashExecResult>(`/sessions/${encodeURIComponent(sessionId)}/slash`, {
    method: 'POST',
    body: JSON.stringify(body),
  });
}
