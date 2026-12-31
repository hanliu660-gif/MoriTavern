import { resolveMessageSpeaker } from '../../utils/groupSpeaker';

export function speakerFor(extra: Record<string, unknown> | undefined, name: string, avatar: string) {
  return resolveMessageSpeaker(extra, name, avatar || null);
}

export function canRegenerate(history: readonly {id:number; role:string; content?:string}[], id: number) {
  const index = history.findIndex(m => m.id === id);
  if (index < 1 || history[index].role !== 'assistant') return false;
  for (let i = index - 1; i >= 0; i--) {
    if (history[i].role === 'user') return history[i].content?.trim() !== '';
  }
  return false;
}

// 体验版按原稿顺序写入三个开场，导入角色后角色列表的位置会变化。
export function sceneFor(places: Record<string, string> | undefined, session: string | null, fallback: number) {
  const index = session && places ? Object.keys(places).indexOf(session) : -1;
  return ['home','station','voyage'][(index < 0 ? Math.max(0, fallback) : index) % 3];
}

// 与生成诊断的单次确认使用同一组调用标识，只有可以实际处理的请求才显示入口。
export function waitingForAuthorization(
  calls: readonly { status: string; runId?: string; callId?: string; sessionId?: string; answered?: boolean }[],
  sessionId?: string | null,
) {
  return sessionId !== null && calls.some(t => t.status === 'authorization_required' && !t.answered &&
    t.runId && t.callId && (!t.sessionId || t.sessionId === sessionId));
}
