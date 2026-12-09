export interface VoicePalette {
  ink: string;
  soft: string;
  line: string;
  label: string;
}

const PALETTES: Record<string, VoicePalette> = {
  coral: { ink: '#be5a66', soft: '#fdf0f1', line: '#f3c7cd', label: '珊瑚粉' },
  navy: { ink: '#33476b', soft: '#eef2f8', line: '#c8d2e2', label: '藏青' },
  amber: { ink: '#a5680b', soft: '#fdf5e3', line: '#efd9a7', label: '琥珀黄' },
  teal: { ink: '#27756c', soft: '#ebf6f3', line: '#bfe2dc', label: '青绿' },
  purple: { ink: '#66527f', soft: '#f4f0f8', line: '#d9cfe5', label: '暮紫' },
  slate: { ink: '#5f6672', soft: '#f1f2f4', line: '#d7d9de', label: '石板灰' },
};

export type VoiceTone = keyof typeof PALETTES;

function hash(value: string): number {
  let result = 0;
  for (let index = 0; index < value.length; index += 1) {
    result = (result * 31 + value.charCodeAt(index)) >>> 0;
  }
  return result;
}

/** Stable, low-saturation palette per voice. No arbitrary rainbow in the rack. */
export function voiceTone(voiceId: string, displayName: string): VoiceTone {
  if (/原声|直通|bypass/i.test(displayName)) return 'slate';
  if (/女|柔|甜|清亮|少女/.test(displayName)) return 'coral';
  if (/男|沉稳|大叔|磁性/.test(displayName)) return 'navy';
  if (/电台|指挥|播报|新闻/.test(displayName)) return 'amber';
  if (/少年|青年|元气/.test(displayName)) return 'teal';
  if (/烟|低|沙哑|暗/.test(displayName)) return 'purple';
  const keys: VoiceTone[] = ['coral', 'navy', 'amber', 'teal', 'purple'];
  return keys[hash(voiceId) % keys.length] ?? 'slate';
}

export function voicePalette(voiceId: string, displayName: string): VoicePalette {
  return PALETTES[voiceTone(voiceId, displayName)] ?? PALETTES.slate!;
}
