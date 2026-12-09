import { useMemo, useRef } from 'react';
import { Mic } from 'lucide-react';
import { formatDbReadout, dbToMeterScale, rmsToDb } from '@/lib/format';
import { useTelemetry } from '@/telemetry/use-telemetry';
import { cn } from '@/lib/cn';

const BARS = 72;
const READOUT_INTERVAL_MS = 120;

/**
 * Wide live-input rail under the presets. Every bar is driven through a ref;
 * the 30 Hz telemetry stream never re-renders this component.
 */
export function VoiceInputStrip({ active }: { active: boolean }) {
  const barRefs = useRef<(HTMLSpanElement | null)[]>([]);
  const readoutRef = useRef<HTMLSpanElement>(null);
  const lastAt = useRef(0);
  const lastReadoutAt = useRef(0);
  const lastText = useRef('');

  const shape = useMemo(
    () => Array.from({ length: BARS }, (_, index) => 0.35 + Math.abs(Math.sin((index + 1) * 1.13)) * 0.65),
    [],
  );

  useTelemetry((tick) => {
    if (!active) return;
    const now = performance.now();
    if (now - lastAt.current < 60) return;
    lastAt.current = now;
    const speaking = tick.vad_state !== 'Silence';
    const level = dbToMeterScale(rmsToDb(tick.input_rms));
    barRefs.current.forEach((element, index) => {
      if (element === null) return;
      const movement = speaking ? 0.35 + Math.abs(Math.sin(now / 90 + index * 0.55)) * 0.65 : 1;
      const scale = speaking ? Math.max(0.12, Math.min(1, (shape[index] ?? 0.5) * movement * (0.5 + level))) : 0.18;
      element.style.transform = `scaleY(${scale.toFixed(3)})`;
    });

    const readout = readoutRef.current;
    if (readout !== null && now - lastReadoutAt.current >= READOUT_INTERVAL_MS) {
      lastReadoutAt.current = now;
      const text = formatDbReadout(rmsToDb(tick.input_rms));
      if (text !== lastText.current) {
        readout.textContent = text;
        lastText.current = text;
      }
    }
  }, active);

  return (
    <div className="flex h-[58px] shrink-0 items-center gap-3 rounded-card border border-line bg-panel px-3 shadow-[0_1px_3px_rgba(0,0,0,0.05)]">
      <div className="flex w-[108px] shrink-0 items-center gap-2">
        <span
          className={cn('flex h-6 w-6 items-center justify-center rounded-full border', active ? 'border-signal/25 bg-signal-soft text-signal' : 'border-line bg-raised text-ink-3')}
        >
          <Mic className="h-3 w-3" strokeWidth={1.75} />
        </span>
        <div className="min-w-0">
          <div className="text-[10px] font-semibold text-ink">实时输入</div>
          <div className="mt-0.5 flex items-center gap-1.5 text-[9px] text-ink-3">
            <span className={cn('h-1.5 w-1.5 rounded-full', active ? 'bg-ok' : 'bg-ink-3')} />
            {active ? '正在拾音' : '等待引擎'}
          </div>
        </div>
      </div>

      <div className="relative flex h-[34px] min-w-0 flex-1 items-center gap-[3px] overflow-hidden" aria-hidden="true">
        {Array.from({ length: BARS }, (_, index) => (
          <span
            key={index}
            ref={(element) => {
              barRefs.current[index] = element;
            }}
            className="min-w-[2px] flex-1 origin-center rounded-full bg-signal transition-transform duration-75"
            style={{ height: `${10 + Math.round((shape[index] ?? 0.5) * 20)}px`, opacity: active ? 0.7 : 0.25 }}
          />
        ))}
      </div>

      <span ref={readoutRef} className="w-[58px] shrink-0 text-right font-mono text-[12px] font-medium text-ink tabular">
        -∞ dB
      </span>
    </div>
  );
}
