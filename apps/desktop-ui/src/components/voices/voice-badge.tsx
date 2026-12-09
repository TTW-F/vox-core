import { voiceFingerprint } from '@/lib/fingerprint';
import { cn } from '@/lib/cn';
import { voicePalette } from '@/lib/voice-color';

export interface VoiceBadgeProps {
  voiceId: string;
  displayName: string;
  size?: 'sm' | 'md';
  className?: string;
}

/** Compact voice-print badge: one stable colour plus its own waveform silhouette. */
export function VoiceBadge({ voiceId, displayName, size = 'md', className }: VoiceBadgeProps) {
  const palette = voicePalette(voiceId, displayName);
  const values = voiceFingerprint(voiceId, 7);

  return (
    <span
      aria-hidden="true"
      className={cn(
        'inline-flex shrink-0 items-center justify-center gap-[2px] rounded-[6px] border',
        size === 'sm' ? 'h-7 w-7' : 'h-9 w-9',
        className,
      )}
      style={{ backgroundColor: palette.soft, borderColor: palette.line, color: palette.ink }}
    >
      {values.map((value, index) => (
        <span
          key={index}
          className="w-[2px] rounded-full"
          style={{ height: `${Math.max(3, Math.round(value * (size === 'sm' ? 14 : 19)))}px`, backgroundColor: palette.ink, opacity: 0.82 }}
        />
      ))}
    </span>
  );
}
