import { useMemo, useRef } from 'react';
import { cn } from '@/lib/cn';
import { voiceFingerprint } from '@/lib/fingerprint';
import { dbToMeterScale, rmsToDb } from '@/lib/format';
import { useTelemetry } from '@/telemetry/use-telemetry';

export interface VoiceFingerprintProps {
  voiceId: string;
  active?: boolean;
  height?: number;
  bars?: number;
  /** Bars dance with the live input level while the user is speaking. */
  live?: boolean;
  /** Stable voice colour for the idle silhouette; live/active overrides it. */
  color?: string;
  className?: string;
}

const LIVE_INTERVAL_MS = 66;

/**
 * Deterministic waveform silhouette derived from the voice id.
 * It is the product's only artwork: a voice keeps the same shape across
 * sessions, so the grid is scannable by shape instead of by avatar.
 */
export function VoiceFingerprint({
  voiceId,
  active = false,
  height = 18,
  bars = 32,
  live = false,
  color,
  className,
}: VoiceFingerprintProps) {
  const values = useMemo(() => voiceFingerprint(voiceId, bars), [voiceId, bars]);
  const barRefs = useRef<(HTMLSpanElement | null)[]>([]);
  const lastAt = useRef(0);
  const idle = useRef(false);

  useTelemetry(
    (tick) => {
      const speaking = tick.vad_state !== 'Silence';
      if (!speaking && idle.current) return;
      const now = performance.now();
      if (now - lastAt.current < LIVE_INTERVAL_MS) return;
      lastAt.current = now;
      idle.current = !speaking;

      const level = dbToMeterScale(rmsToDb(tick.input_rms));
      barRefs.current.forEach((element, index) => {
        if (element === null) return;
        const base = values[index] ?? 0.5;
        const wave = speaking ? 0.4 + 0.6 * Math.abs(Math.sin(now / 110 + index * 0.9)) : 1;
        const scale = speaking
          ? Math.max(0.14, Math.min(1, base * wave * (0.6 + level * 0.8)))
          : 1;
        element.style.transform = `scaleY(${scale.toFixed(3)})`;
      });
    },
    live,
  );

  return (
    <div
      className={cn('flex items-end gap-[2px]', className)}
      style={{ height }}
      aria-hidden="true"
    >
      {values.map((value, index) => (
        <span
          key={index}
          ref={(element) => {
            barRefs.current[index] = element;
          }}
          className={cn(
            'min-w-[2px] max-w-[4px] flex-1 origin-bottom rounded-full',
            active && 'bg-signal',
            !active && color === undefined && 'bg-line-strong',
          )}
          style={{
            height: `${Math.max(2, Math.round(value * height))}px`,
            backgroundColor: active ? undefined : color,
            opacity: active ? 0.55 + (values[index] ?? 0.5) * 0.45 : color === undefined ? 1 : 0.55,
          }}
        />
      ))}
    </div>
  );
}
