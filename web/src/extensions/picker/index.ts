import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import { isAndroid } from '../../platform';
import type { UserMedia } from '../contract';
import { encodeBytes } from '../binary';
import { fileKind } from '../studio/files';

type MediaKind = 'image' | 'audio';
type Picker = (name: string, kind: MediaKind, signal: AbortSignal) => Promise<UserMedia | null>;
interface Request {
  id: number;
  name: string;
  kind: MediaKind;
  signal: AbortSignal;
  finish(value: UserMedia | null): void;
}

const MAX_SIZE = 1024 * 1024;
let mountedPicker: Picker | null = null;

/** 仅宿主在确认有效的点击和插件代次后调用。没有可用的确认界面时默认取消。 */
export function pickPluginMedia(name: string, kind: MediaKind, signal: AbortSignal): Promise<UserMedia | null> {
  if (!mountedPicker || signal.aborted || !name.trim() || (kind !== 'audio' && kind !== 'image')) return Promise.resolve(null);
  return mountedPicker(name, kind, signal);
}

function mediaType(file: File, kind: MediaKind): string {
  if (!file.size || file.size > MAX_SIZE) throw new Error('请选择非空且不超过 1 MiB 的文件。');
  const name = file.name;
  if (!name.trim() || name.startsWith('.') || [...name].length > 120 || /[\\/:\p{Cc}\p{Cf}]/u.test(name)) {
    throw new Error('文件名不能是隐藏名、含路径或超过 120 个字符。');
  }
  const ext = /\.([a-z0-9]+)$/i.exec(name)?.[1]?.toLowerCase();
  const unsupported = kind === 'audio' ? '请选择 MP3 或 WAV 音频。' : '请选择 PNG、JPEG 或 WebP 图片。';
  if (!ext) throw new Error(unsupported);
  let mime: string;
  try { mime = fileKind('assets/selected.' + ext); }
  catch { throw new Error(unsupported); }
  if (!mime.startsWith(kind + '/')) throw new Error(unsupported);
  const declared = file.type.toLowerCase();
  if (mime !== declared && !(mime === 'audio/wav' && declared === 'audio/x-wav')) {
    throw new Error('文件类型与扩展名不一致，请选择原始文件。');
  }
  return mime;
}

function mp3Header(bytes: Uint8Array): boolean {
  let start = 0;
  if (bytes[0] === 73 && bytes[1] === 68 && bytes[2] === 51) {
    if (bytes.length < 10 || bytes[3] < 2 || bytes[3] > 4) return false;
    for (let i = 6; i < 10; i++) {
      if (bytes[i] > 127) return false;
      start = 128 * start + bytes[i];
    }
    start += bytes[3] === 4 && (bytes[5] & 16) !== 0 ? 20 : 10;
  }
  if (start + 4 > bytes.length) return false;
  const channel = bytes[start + 1];
  const rate = bytes[start + 2];
  return bytes[start] === 255 && (channel & 224) === 224 && ((channel >> 3) & 3) !== 1 &&
    ((channel >> 1) & 3) === 1 && ((rate >> 2) & 3) !== 3 && (rate >> 4) > 0 && (rate >> 4) < 15;
}

/** 在显示可提交状态之前先做格式初筛。完整解码仍由媒体服务负责。 */
function headerMatches(bytes: Uint8Array, mime: string): boolean {
  const header = String.fromCharCode(...bytes.subarray(0, 12));
  if (mime === 'image/png') return header.startsWith('\x89PNG\r\n\x1a\n');
  if (mime === 'image/jpeg') return header.startsWith('\xff\xd8\xff');
  if (mime === 'audio/mpeg') return mp3Header(bytes);
  if (bytes.length < 12 || !header.startsWith('RIFF')) return false;
  if (new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(4, true) + 8 !== bytes.length) return false;
  return (mime === 'image/webp' && header.endsWith('WEBP')) || (mime === 'audio/wav' && header.endsWith('WAVE'));
}

export function usePluginMediaPicker() {
  const current = shallowRef<Request | null>(null);
  const chosen = shallowRef<UserMedia | null>(null);
  const reading = ref(false);
  const error = ref('');
  let generation = 0;
  const accept = computed(() => {
    const image = current.value?.kind === 'image';
    const mime = image ? 'image/png,image/jpeg,image/webp' : 'audio/mpeg,audio/wav,audio/x-wav';
    return isAndroid ? mime : mime + (image ? ',.png,.jpg,.jpeg,.webp' : ',.mp3,.wav');
  });

  function clear() {
    generation++;
    reading.value = false;
    chosen.value = null;
    error.value = '';
  }
  function finish(value: UserMedia | null) {
    const request = current.value;
    if (!request) return;
    current.value = null;
    clear();
    request.signal.removeEventListener('abort', cancel);
    request.finish(request.signal.aborted ? null : value);
  }
  function cancel() { finish(null); }
  function submit() {
    if (!reading.value && chosen.value) finish(chosen.value);
  }
  const start: Picker = (name, kind, signal) => {
    if (current.value || signal.aborted) return Promise.resolve(null);
    clear();
    return new Promise<UserMedia | null>(resolve => {
      current.value = { name, kind, signal, finish: resolve, id: generation };
      signal.addEventListener('abort', cancel, { once: true });
    });
  };
  async function choose(file: File | undefined) {
    const request = current.value;
    if (!request || request.signal.aborted) return;
    clear();
    if (!file) return;
    const ticket = generation;
    const active = () => current.value === request && ticket === generation && !request.signal.aborted;
    let mime: string;
    try { mime = mediaType(file, request.kind); }
    catch (e) {
      error.value = e instanceof Error ? e.message : '请选择支持的文件类型。';
      return;
    }
    reading.value = true;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (!active()) return;
      if (bytes.length !== file.size || !headerMatches(bytes, mime)) {
        error.value = '文件内容与格式不一致，请重新选择。';
        return;
      }
      chosen.value = { name: file.name, mime, base64: encodeBytes(bytes) };
    } catch {
      if (active()) error.value = '未能读取文件，请重新选择。';
    } finally {
      if (active()) reading.value = false;
    }
  }
  onMounted(() => { if (!mountedPicker) mountedPicker = start; });
  onBeforeUnmount(() => {
    if (mountedPicker === start) mountedPicker = null;
    cancel();
  });
  return { current, chosen, reading, error, accept, choose, cancel, submit };
}
