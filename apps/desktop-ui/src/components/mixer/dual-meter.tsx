import { useRef } from 'react';
import { dbToMeterScale, formatDbReadout, METER_FLOOR_DB, rmsToDb } from '@/lib/format';
import { useTelemetry } from '@/telemetry/use-telemetry';

const ATTACK_MS = 28;
const RELEASE_MS = 210;
const PEAK_HOLD_MS = 650;
const PEAK_DECAY_PER_MS = 0.0006;
const READOUT_INTERVAL_MS = 120;

function MeterColumn({ channel, label }: { channel: 'input' | 'output'; label: string }) {
  const fillRef = useRef<HTMLDivElement>(null);
  const peakRef = useRef<HTMLDivElement>(null);
  const readoutRef = useRef<HTMLSpanElement>(null);
  const cache = useRef({
    db: METER_FLOOR_DB,
    level: 0,
    peak: 0,
    peakHoldUntil: 0,
    peakWritten: -1,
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
    const targetDb = Math.max(METER_FLOOR_DB, rmsToDb(rms));
    const tau = targetDb > state.db ? ATTACK_MS : RELEASE_MS;
    state.db += (targetDb - state.db) * (1 - Math.exp(-dt / tau));

    const level = dbToMeterScale(state.db);
    const fill = fillRef.current;
    if (fill !== null && Math.abs(level - state.level) > 0.002) {
      fill.style.clipPath = `inset(${(100 - level * 100).toFixed(1)}% 0 0 0)`;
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
      const bottom = `${(Math.min(0.985, state.peak) * 100).toFixed(1)}%`;
      if (bottom !== state.peakWritten.toString()) peak.style.bottom = bottom;
      state.peakWritten = state.peak;
    }

    const readout = readoutRef.current;
    if (readout !== null && now - state.readoutAt >= READOUT_INTERVAL_MS) {
      const text = state.db <= -85 ? '-∞' : formatDbReadout(state.db).replace(' dB', '');
      if (text !== state.readout) {
        readout.textContent = text;
        state.readout = text;
      }
      state.readoutAt = now;
    }
  });

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col items-center" aria-label={`${label}实时电平`}>
      <span className="font-mono text-[9px] tracking-[0.1em] text-ink-3">{label}</span>
      <div className="relative mt-2 flex min-h-[96px] w-full flex-1 items-stretch justify-center gap-2 rounded-ctl border border-line bg-raised/60 px-2 py-2">
        <div className="flex flex-col justify-between py-0.5 font-mono text-[8px] text-ink-3 tabular">
          <span>0</span>
          <span>-12</span>
          <span>-24</span>
          <span>-36</span>
          <span>-48</span>
          <span>-60</span>
        </div>
        <div className="relative h-full w-7 shrink-0 overflow-hidden rounded-full border border-line bg-panel">
          <div
            ref={fillRef}
            className="absolute inset-0"
            style={{
              clipPath: 'inset(100% 0 0 0)',
              backgroundImage: 'linear-gradient(0deg, #fdba74 0%, #f97316 62%, #ea580c 84%, #dc2626 100%)',
            }}
          />
          <div ref={peakRef} style={{ bottom: '0%' }} className="absolute inset-x-0 h-px bg-ink" />
          <div className="pointer-events-none absolute inset-x-0 top-[25%] h-px bg-panel/50" />
          <div className="pointer-events-none absolute inset-x-0 top-1/2 h-px bg-panel/50" />
          <div className="pointer-events-none absolute inset-x-0 top-[75%] h-px bg-panel/50" />
        </div>
      </div>
      <div className="mt-1.5 flex items-baseline gap-1 font-mono text-ink tabular">
        <span ref={readoutRef} className="text-[11px] font-medium">
          -∞
        </span>
        <span className="text-[8px] text-ink-3">dB</span>
      </div>
    </div>
  );
}

/** Two true vertical meters; telemetry writes refs only, never React state. */
export function DualMeter() {
  return (
    <div className="flex min-h-0 flex-1 gap-2">
      <MeterColumn channel="input" label="输入" />
      <MeterColumn channel="output" label="输出" />
    </div>
  );
}
