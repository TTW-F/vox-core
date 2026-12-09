import type { HotkeyAction, HotkeyBinding, VoiceAsset } from '@/ipc/protocol';

export interface GlobalHotkeySlot {
  action: HotkeyAction;
  label: string;
  hint: string;
}

export const GLOBAL_HOTKEY_SLOTS: GlobalHotkeySlot[] = [
  { action: 'ToggleBypass', label: '开关变声', hint: '在原声与变声之间切换' },
  { action: 'NextVoice', label: '下一音色', hint: '按列表顺序切到下一个音色' },
  { action: 'ToggleWalkieTalkie', label: '开关对讲机', hint: '切换对讲机音效' },
];

export const HOTKEY_ACTION_LABELS: Record<HotkeyAction, string> = {
  ToggleBypass: '开关变声',
  NextVoice: '下一音色',
  ToggleWalkieTalkie: '开关对讲机',
  SelectVoice: '切换音色',
};

/** Rebuilds the full binding list from global slots plus per-voice hotkeys. */
export function buildBindings(voices: VoiceAsset[], bindings: HotkeyBinding[]): HotkeyBinding[] {
  const globals = GLOBAL_HOTKEY_SLOTS.map(({ action }) => ({
    action,
    accelerator: bindings.find((item) => item.action === action)?.accelerator ?? '',
    voice_id: null,
  }));
  const perVoice = voices
    .filter((voice) => voice.hotkey !== null && voice.hotkey !== '')
    .map((voice) => ({
      action: 'SelectVoice' as const,
      accelerator: voice.hotkey ?? '',
      voice_id: voice.voice_id,
    }));
  return [...globals, ...perVoice];
}

function isSameBinding(a: HotkeyBinding, b: HotkeyBinding): boolean {
  return a.action === b.action && a.voice_id === b.voice_id;
}

export function describeBinding(binding: HotkeyBinding, voices: VoiceAsset[]): string {
  if (binding.action !== 'SelectVoice') return HOTKEY_ACTION_LABELS[binding.action];
  const voice = voices.find((item) => item.voice_id === binding.voice_id);
  return voice === undefined ? '切换音色' : `切换到「${voice.display_name}」`;
}

/** Returns a human label for whatever already owns `accelerator`, or null. */
export function findConflict(
  bindings: HotkeyBinding[],
  accelerator: string,
  self: HotkeyBinding,
  voices: VoiceAsset[],
): string | null {
  const hit = bindings.find(
    (item) => item.accelerator === accelerator && !isSameBinding(item, self),
  );
  return hit === undefined ? null : describeBinding(hit, voices);
}
