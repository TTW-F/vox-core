import { useMemo, useRef } from 'react';
import { Cpu, Headphones, Mic } from 'lucide-react';
import { INFERENCE_BACKEND_LABELS, type InferenceBackend } from '@/ipc/protocol';
import { dbToMeterScale, formatDbReadout, formatMs, rmsToDb } from '@/lib/format';
import { useEngine, selectSnapshot } from '@/store/use-engine';
import { useTelemetry } from '@/telemetry/use-telemetry';
import { cn } from '@/lib/cn';

const BARS = 96;

/**
 * Wide-window end-to-end monitor. It keeps the lower half of a 1440 px
 * window useful instead of leaving a dead field, and reuses the same
 * ref-driven telemetry path as the compact input rail.
 */
export function SignalScope({ tall = false }: { tall?: boolean }) {
  const snapshot = useEngine(selectSnapshot);
  const bars = useRef<(HTMLSpanElement | null)[]>([]);
  const readout = useRef<HTMLSpanElement>(null);
  const lastAt = useRef(0);
  const lastReadoutAt = useRef(0);
  const lastText = useRef('');

  const shape = useMemo(
    () => Array.from({ length: BARS }, (_, index) => 0.3 + Math.abs(Math.sin((index + 1) * 0.92)) * 0.7),
    [],
  );

  const active = snapshot?.run_state === 'Running';
  useTelemetry((tick) => {
    if (!active) return;
    const now = performance.now();
    if (now - lastAt.current < 60) return;
    lastAt.current = now;
    const speaking = tick.vad_state !== 'Silence';
    const level = dbToMeterScale(rmsToDb(tick.input_rms));
    bars.current.forEach((element, index) => {
      if (element === null) return;
      const movement = speaking ? 0.35 + Math.abs(Math.sin(now / 100 + index * 0.5)) * 0.65 : 1;
      const scale = speaking ? Math.max(0.1, Math.min(1, (shape[index] ?? 0.5) * movement * (0.45 + level))) : 0.16;
      element.style.transform = `scaleY(${scale.toFixed(3)})`;
    });

    if (readout.current !== null && now - lastReadoutAt.current >= 120) {
      lastReadoutAt.current = now;
      const text = formatDbReadout(rmsToDb(tick.input_rms));
      if (text !== lastText.current) {
        readout.current.textContent = text;
        lastText.current = text;
      }
    }
  }, active);

  if (snapshot === null) return null;

  const inputName = snapshot.endpoints.find((endpoint) => endpoint.id === snapshot.routing.input_id)?.name ?? '未选择麦克风';
  const outputName = snapshot.endpoints.find((endpoint) => endpoint.id === snapshot.routing.output_id)?.name ?? '未选择输出';
  const backend = INFERENCE_BACKEND_LABELS[snapshot.inference.backend as InferenceBackend] ?? '游戏护航';

  return (
    <section
      className={cn(
        'hidden min-h-[180px] flex-1 flex-col rounded-card border border-line bg-panel p-4 shadow-[0_1px_3px_rgba(0,0,0,0.05)] min-[1200px]:flex',
        tall ? 'min-[1400px]:min-h-[360px]' : 'min-[1400px]:min-h-[260px]',
      )}
    >
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-line pb-3">
        <div className="flex items-center gap-2">
          <span className="text-[11px] font-semibold text-ink">实时链路</span>
          <span className="text-[10px] text-ink-3">从你说出口，到队友听见</span>
        </div>
      </div>

      <div className="flex min-h-0 flex-1 items-center gap-4 py-2">
        <div className="flex w-[92px] shrink-0 flex-col gap-1">
          <span className="text-[9px] tracking-[0.05em] text-ink-3">实时输入</span>
          <span className="flex items-center gap-1.5 text-[10px] text-ink-2">
            <span className={cn('h-1.5 w-1.5 rounded-full', active ? 'bg-ok' : 'bg-ink-3')} />
            {active ? '正在拾音' : '等待引擎'}
          </span>
        </div>

        <div className="relative flex h-[84px] min-w-0 flex-1 items-center gap-[3px] overflow-hidden min-[1400px]:h-[120px]" aria-hidden="true">
          {Array.from({ length: BARS }, (_, index) => (
            <span
              key={index}
              ref={(element) => {
                bars.current[index] = element;
              }}
              className="min-w-[2px] max-w-[4px] flex-1 origin-center rounded-full bg-signal transition-transform duration-75"
              style={{ height: `${16 + Math.round((shape[index] ?? 0.5) * 64)}px`, opacity: active ? 0.72 : 0.24 }}
            />
          ))}
        </div>

        <div className="w-[86px] shrink-0 text-right">
          <div className="font-mono text-[22px] leading-6 font-semibold text-ink tabular">
            {formatMs(snapshot.metrics.latency_ms)}
          </div>
          <div className="mt-1 text-[9px] text-ink-3">端到端</div>
        </div>
      </div>

      <div className="flex shrink-0 flex-wrap gap-2 border-t border-line pt-3 text-[10px] text-ink-2">
        <span className="inline-flex min-w-0 items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
          <Mic className="h-3 w-3 shrink-0 text-ink-3" strokeWidth={1.75} />
          <span className="truncate">{inputName}</span>
        </span>
        <span className="inline-flex items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
          <Cpu className="h-3 w-3 shrink-0 text-ink-3" strokeWidth={1.75} />
          {backend}
        </span>
        <span className="inline-flex min-w-0 items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
          <Headphones className="h-3 w-3 shrink-0 text-ink-3" strokeWidth={1.75} />
          <span className="truncate">{outputName}</span>
        </span>
        <span ref={readout} className="ml-auto self-center font-mono text-[10px] text-ink-3 tabular">
          -∞ dB
        </span>
      </div>
    </section>
  );
}
