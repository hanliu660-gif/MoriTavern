/** Mori Plugin API v1. Objects crossing the VM boundary must be ordinary JSON. */
export type Scalar = string | number | boolean;
export type JsonValue = null | Scalar | JsonValue[] | { [key: string]: JsonValue };
export type PackageFile = { path: string; text: string; base64?: never } |
  { path: string; base64: string; text?: never };
export const CAPABILITIES = [
  'ui', 'theme', 'chat.read', 'chat.draft', 'chat.write',
  'character.read', 'character.write', 'worldbook.read', 'worldbook.write',
  'memory.read', 'memory.write', 'variables.read', 'variables.write',
  'model', 'events', 'storage', 'settings', 'media', 'debug',
] as const;
export type Capability = typeof CAPABILITIES[number];
export type PluginKind = 'theme' | 'panel' | 'story' | 'utility';
export type SettingSpec =
  | { type: 'boolean'; label: string; default: boolean }
  | { type: 'text'; label: string; default: string }
  | { type: 'number'; label: string; default: number; min: number; max: number }
  | { type: 'select'; label: string; default: string; options: string[] };
export type PluginSettings = Record<string, Scalar>;
export type PluginStorage = Record<string, JsonValue>;
export interface PluginManifest {
  apiVersion: 1;
  id: string;
  name: string;
  author: string;
  version: string;
  minHostVersion: string;
  description?: string;
  entry: 'main.js';
  types: PluginKind[];
  permissions: Capability[];
  settings: Record<string, SettingSpec>;
  assets: string[];
}
export interface PluginInfo {
  manifest: PluginManifest;
  digest: string;
  revision: string;
  enabled: boolean;
  previous: PluginManifest | null;
  settings: PluginSettings;
  failures: number;
  lastError: string | null;
}
export interface PluginLibrary {
  libraryId: string;
  retained: { id: string; revision: string }[];
  safeMode: boolean;
  items: PluginInfo[];
}
export interface InspectedPackage { manifest: PluginManifest; digest: string; files: PackageFile[] }
export interface StoryMessage { id: number; role: 'user' | 'assistant' | 'system'; content: string }
export interface StoryCharacter { id: string; name: string; description: string; firstMes: string }
export interface StoryEntry { id: string; title: string; content: string }
export interface StoryMemory { id: string; content: string }
export interface UserMedia { name: string; mime: string; base64: string }
export interface HostContext {
  appearance: { dark: boolean; theme: string; mobile: boolean };
  session?: { id: string; title: string };
  messages?: StoryMessage[];
  character?: StoryCharacter;
  entries?: StoryEntry[];
  memories?: StoryMemory[];
  variables?: Record<string, JsonValue>;
}
export const EVENT_NAMES = [
  'start', 'stop', 'action', 'message', 'session', 'character', 'theme', 'settings',
  'modelResult', 'mediaResult', 'result',
] as const;
export type EventName = typeof EVENT_NAMES[number];
export interface PluginEvent {
  type: EventName;
  id?: string;
  text?: string;
  ok?: boolean;
  media?: UserMedia;
}
export interface RuntimeInput {
  manifest: PluginManifest;
  hostVersion: string;
  preview: boolean;
  event: PluginEvent;
  context: HostContext;
  storage: PluginStorage;
  settings: PluginSettings;
}
export interface ButtonSpec { id: string; label: string }
export interface PanelSpec {
  id: string;
  title: string;
  text: string;
  image?: string;
  buttons?: ButtonSpec[];
}
export interface Palette {
  background: string;
  surface: string;
  text: string;
  accent: string;
  button: string;
  buttonText: string;
  image?: string;
  decoration?: string;
}
export interface ThemeSpec {
  light: Palette;
  dark: Palette;
  font: 'system' | 'serif' | 'sans-serif' | 'monospace';
  radius?: number;
}
export interface PluginView {
  panels: PanelSpec[];
  buttons: ButtonSpec[];
  shortcuts: ButtonSpec[];
  theme?: ThemeSpec;
}
export type PluginAction =
  | { type: 'ui.dialog'; panel: PanelSpec }
  | { type: 'ui.toast'; text: string }
  | { type: 'chat.draft'; text: string }
  | { type: 'chat.edit'; id: number; text: string }
  | { type: 'character.update'; patch: { name?: string; description?: string; firstMes?: string } }
  | { type: 'worldbook.update'; id: string; text: string }
  | { type: 'memory.add'; text: string }
  | { type: 'memory.update'; id: string; text: string }
  | { type: 'variables.set'; key: string; value: JsonValue }
  | { type: 'model.generate'; prompt: string; maxTokens: number }
  | { type: 'media.pick'; kind: 'image' | 'audio' }
  | { type: 'plugin.uninstall' };
export interface DebugLine { level: 'info' | 'warn' | 'error'; text: string }
export interface RuntimeReply {
  view: PluginView;
  actions: PluginAction[];
  subscriptions: EventName[];
  storage: PluginStorage;
  logs: DebugLine[];
}
export interface RunResult extends RuntimeReply { elapsedMs: number; revision: string }
export interface UiPresentation {
  id: string;
  name: string;
  view: PluginView;
  assets: Record<string, string>;
}

