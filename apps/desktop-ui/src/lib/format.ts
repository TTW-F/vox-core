export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function rmsToDb(rms: number): number {
  if (!(rms > 0)) return -90;
  return clamp(20 * Math.log10(rms), -90, 0);
}

/** Meter scale spans -60 dBFS .. 0 dBFS so quiet speech still reads clearly. */
export const METER_FLOOR_DB = -60;

export function dbToMeterScale(db: number): number {
  return clamp((db - METER_FLOOR_DB) / -METER_FLOOR_DB, 0, 1);
}

export function formatSigned(value: number, digits: number, unit: string): string {
  const rounded = Number(value.toFixed(digits));
  const sign = rounded > 0 ? '+' : '';
  return `${sign}${rounded.toFixed(digits)} ${unit}`;
}

export function formatMs(value: number): string {
  return `${Math.round(value)} ms`;
}

export function formatPercent(value: number): string {
  return `${value.toFixed(1)}%`;
}

export function formatDbReadout(db: number): string {
  if (db <= -89) return '-∞ dB';
  return `${db.toFixed(1)} dB`;
}

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta']);

const NAMED_KEYS: Record<string, string> = {
  ' ': 'Space',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Enter: 'Enter',
  Tab: 'Tab',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
};

function normalizeKey(key: string, code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad\d$/.test(code)) return `Num${code.slice(6)}`;
  if (/^F\d{1,2}$/.test(code)) return code;
  return NAMED_KEYS[key] ?? null;
}

/**
 * Builds a global-hotkey accelerator from a key event.
 * Returns null while only modifiers are held, or when no modifier is held —
 * bare keys would steal ordinary typing from the game.
 */
export function hotkeyFromEvent(event: {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}): string | null {
  if (MODIFIER_KEYS.has(event.key)) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  if (event.metaKey) parts.push('Win');
  if (parts.length === 0) return null;
  const key = normalizeKey(event.key, event.code);
  if (key === null) return null;
  parts.push(key);
  return parts.join('+');
}
