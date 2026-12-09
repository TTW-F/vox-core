import { useRef } from 'react';
import { cn } from '@/lib/cn';
import { dbToMeterScale, formatDbReadout, METER_FLOOR_DB, rmsToDb } from '@/lib/format';
import { useTelemetry } from '@/telemetry/use-telemetry';

const ATTACK_MS = 28;
const RELEASE_MS = 210;
const PEAK_HOLD_MS = 650;
const PEAK_DECAY_PER_MS = 0.0006;
const READOUT_INTERVAL_MS = 120;

export interface LevelMeterProps {
  channel: 'input' | 'output';
  label: string;
}

/**
 * Meter driven entirely through refs. The fill is a fixed ok/warn/danger
 * gradient revealed by a `clip-path`, so the gradient never squashes; the peak
 * marker is a `translateX`. No React state — 30 Hz costs zero renders.
 *
 * Raw RMS is smoothed in the dB domain with a fast attack and a slower release,
 * so speech transients stay visible while the bar and the digits stop twitching
 * on every frame. The peak marker holds, then falls back to the live level.
 */
export function LevelMeter({ channel, label }: LevelMeterProps) {
  const fillRef = useRef<HTMLDivElement>(null);
  const peakRef = useRef<HTMLDivElement>(null);
  const readoutRef = useRef<HTMLSpanElement>(null);
  const cache = useRef({
    db: METER_FLOOR_DB,
    level: 0,
    peak: 0,
    peakHoldUntil: 0,
    peakWritten: -1,
    peakOpacity: -1,
    readout: '',
    readoutAt: 0,
    lastAt: 0,
  });

  useTelemetry((tick) => {
    const now = performance.now();
    const state = cache.current;
    const dt = state.lastAt === 0 ? 33 : Math.min(100, now - state.lastAt);
    state.lastAt = now;

    const rms = channel === 'input' ? tick.input_rms : tick.output_rms;
    const db = rmsToDb(rms);
    const targetDb = Math.max(METER_FLOOR_DB, db);
    const tau = targetDb > state.db ? ATTACK_MS : RELEASE_MS;
    state.db += (targetDb - state.db) * (1 - Math.exp(-dt / tau));

    const level = dbToMeterScale(state.db);
    const fill = fillRef.current;
    if (fill !== null && Math.abs(level - state.level) > 0.002) {
      fill.style.clipPath = `inset(0 ${(100 - level * 100).toFixed(1)}% 0 0)`;
      state.level = level;
    }

    const instant = dbToMeterScale(targetDb);
    if (instant >= state.peak) {
      state.peak = instant;
      state.peakHoldUntil = now + PEAK_HOLD_MS;
    } else if (now > state.peakHoldUntil) {
      state.peak = Math.max(level, state.peak - PEAK_DECAY_PER_MS * dt);
    }
    const peak = peakRef.current;
    if (peak !== null) {
      const visible = state.peak > 0.001;
      const opacity = visible ? 1 : 0;
      if (opacity !== state.peakOpacity) {
        peak.style.opacity = String(opacity);
        state.peakOpacity = opacity;
      }
      if (visible && Math.abs(state.peak - state.peakWritten) > 0.003) {
        peak.style.transform = `translateX(calc(${(state.peak * 100).toFixed(1)}% - 2px))`;
        state.peakWritten = state.peak;
      }
    }

    const readout = readoutRef.current;
    if (readout !== null && now - state.readoutAt >= READOUT_INTERVAL_MS) {
      const text = db <= -85 ? '-∞ dB' : formatDbReadout(state.db);
      if (text !== state.readout) {
        readout.textContent = text;
        state.readout = text;
      }
      state.readoutAt = now;
    }
  });

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between">
        <span className="text-[12px] text-ink-2">{label}</span>
        <span ref={readoutRef} className="font-mono text-[12px] text-ink tabular">
          -∞ dB
        </span>
      </div>
      <div className="relative">
        <div className="relative h-3 w-full overflow-hidden rounded-full border border-line bg-raised">
          <div
            ref={fillRef}
            style={{
              clipPath: 'inset(0 100% 0 0)',
              backgroundImage:
                'linear-gradient(90deg, #fdba74 0%, #f97316 62%, #ea580c 84%, #dc2626 100%)',
            }}
            className={cn('absolute inset-0')}
          />
        </div>
        <div ref={peakRef} style={{ opacity: 0 }} className="pointer-events-none absolute inset-0">
          <div className="h-3 w-[2px] bg-ink" />
        </div>
      </div>
      <div className="flex justify-between font-mono text-[10px] text-ink-3 tabular">
        <span>-60</span>
        <span>-30</span>
        <span>0 dBFS</span>
      </div>
    </div>
  );
}
