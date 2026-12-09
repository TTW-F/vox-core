import { clamp } from './format';

function hashString(input: string): number {
  let hash = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * Deterministic "voice print" silhouette for a voice id.
 * Same id always yields the same bar heights, so a voice stays recognisable
 * across sessions without shipping any avatar artwork.
 */
export function voiceFingerprint(voiceId: string, bars = 18): number[] {
  let state = hashString(voiceId) || 1;
  const values: number[] = [];
  for (let i = 0; i < bars; i += 1) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    const raw = state / 0xffffffff;
    const envelope = 0.42 + 0.58 * Math.sin((Math.PI * (i + 0.5)) / bars);
    values.push(clamp(0.16 + raw * envelope * 0.84, 0.12, 1));
  }
  return values;
}
