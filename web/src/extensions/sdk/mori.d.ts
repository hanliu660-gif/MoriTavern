/** 森屿酒馆 · Mori Plugin API v1 */
import type {
  ButtonSpec, DebugLine, EventName, HostContext, JsonValue, PanelSpec, PluginAction,
  PluginEvent, PluginManifest, Scalar, StoryCharacter, StoryEntry, StoryMemory, StoryMessage,
  ThemeSpec,
} from '../contract';
export type { ButtonSpec, DebugLine, EventName, JsonValue, PanelSpec, PluginEvent, PluginManifest, ThemeSpec };
export type Handler = (event: Readonly<PluginEvent>) => void;
export type MoriErrorCode = 'PERMISSION' | 'INVALID' | 'LIMIT' | 'CONTEXT' | 'ASYNC' | 'UNSUPPORTED';
export interface MoriError extends Error { code: MoriErrorCode }
export type CharacterPatch = Extract<PluginAction, { type: 'character.update' }>['patch'];
export interface Mori {
  readonly plugin: {
    readonly id: string;
    readonly version: string;
    readonly hostVersion: string;
    readonly preview: boolean;
    readonly status: 'running' | 'stopping' | 'preview';
    onStart(handler: Handler): void;
    onStop(handler: Handler): void;
    uninstall(): void;
  };
  readonly ui: {
    panel(panel: PanelSpec): void;
    dialog(panel: PanelSpec): void;
    button(button: ButtonSpec): void;
    shortcut(button: ButtonSpec): void;
    toast(text: string): void;
  };
  readonly theme: {
    current(): Readonly<HostContext['appearance']>;
    apply(spec: ThemeSpec): void;
  };
  readonly chat: {
    current(): HostContext['session'] | null;
    messages(limit?: number): StoryMessage[];
    setDraft(text: string): void;
    edit(id: number, text: string): void;
  };
  readonly character: {
    current(): StoryCharacter | null;
    update(patch: CharacterPatch): void;
  };
  readonly worldbook: {
    query(search?: string): StoryEntry[];
    update(id: string, text: string): void;
  };
  readonly memory: {
    query(search?: string): StoryMemory[];
    add(text: string): void;
    update(id: string, text: string): void;
  };
  readonly variables: {
    get(key: string): JsonValue | undefined;
    set(key: string, value: JsonValue): void;
    getLocal(key: string): JsonValue | undefined;
    setLocal(key: string, value: JsonValue): void;
  };
  readonly model: {
    generate(prompt: string, maxTokens?: number): void;
  };
  readonly events: {
    on(name: EventName, handler: Handler): () => void;
  };
  readonly storage: {
    get(key: string): JsonValue | undefined;
    set(key: string, value: JsonValue): void;
    remove(key: string): void;
    keys(): string[];
  };
  readonly settings: {
    get(key: string): Scalar | undefined;
    all(): Record<string, Scalar>;
  };
  readonly media: {
    pick(kind: 'image' | 'audio'): void;
    asset(path: string): string;
  };
  readonly debug: {
    log(text: string): void;
    warn(text: string): void;
    error(text: string): void;
    elapsed(): number;
  };
}
declare global {
  const mori: Mori;
}

