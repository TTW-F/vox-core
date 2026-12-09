import { useRef } from 'react';
import { Tooltip } from '@/components/ui/tooltip';
import { cn } from '@/lib/cn';
import { useTelemetry } from '@/telemetry/use-telemetry';

export interface StatusCapsuleProps {
  bypass: boolean;
  /** False while no snapshot exists or the audio stream is not running. */
  active: boolean;
  /** False when the engine has no neural voice runtime loaded. */
  aiEnabled: boolean;
}

type LatencyLevel = 'ok' | 'warn' | 'danger';

/** The latency digit is refreshed 4×/s: a number changing every tick is unreadable. */
const LATENCY_INTERVAL_MS = 250;

function levelFor(latencyMs: number): LatencyLevel {
  // ADR-010: end-to-end red line is 300 ms; 260 ms is the early-warning edge.
  if (latencyMs > 300) return 'danger';
  if (latencyMs > 260) return 'warn';
  return 'ok';
}

/**
 * One compact capsule: `112 ms · 休眠`. Both readouts are written straight to
 * the DOM by the telemetry subscription, so a 30 Hz stream never re-renders the
 * title bar.
 */
export function StatusCapsule({ bypass, active, aiEnabled }: StatusCapsuleProps) {
  const latencyRef = useRef<HTMLSpanElement>(null);
  const aiRef = useRef<HTMLSpanElement>(null);
  const dotRef = useRef<HTMLSpanElement>(null);
  const last = useRef({ latency: '', latencyAt: 0, level: '', ai: '' });

  useTelemetry((tick) => {
    if (!active) return;
    const latency = String(Math.round(tick.latency_ms));
    const latencyNode = latencyRef.current;
    if (latencyNode !== null) {
      const now = performance.now();
      if (latency !== last.current.latency && now - last.current.latencyAt >= LATENCY_INTERVAL_MS) {
        latencyNode.textContent = latency;
        last.current.latency = latency;
        last.current.latencyAt = now;
      }
      const level = levelFor(tick.latency_ms);
      if (level !== last.current.level) {
        latencyNode.dataset.level = level;
        last.current.level = level;
      }
    }

    const ai = bypass ? 'off' : !aiEnabled ? 'dsp' : tick.ai_sleeping ? 'sleep' : 'run';
    if (dotRef.current !== null && last.current.ai !== ai) {
      dotRef.current.dataset.state = ai;
      if (aiRef.current !== null) {
        aiRef.current.textContent =
          ai === 'off' ? '原声' : ai === 'dsp' ? '处理' : ai === 'sleep' ? '休眠' : '变声';
      }
      last.current.ai = ai;
    }
  });

  const aiText = active ? null : '未运行';

  return (
    <Tooltip label={bypass ? '当前输出原声' : '端到端延迟 · 变声引擎状态'} side="bottom">
      <div
        className="flex h-8 items-center gap-1.5 rounded-full border border-line bg-canvas px-3 text-[11px] text-ink-2"
        aria-label="实时状态"
      >
        <span
          ref={dotRef}
          data-state={active ? (bypass ? 'off' : aiEnabled ? 'sleep' : 'dsp') : 'off'}
          className={cn(
            'h-1.5 w-1.5 shrink-0 rounded-full bg-warn',
            'data-[state=run]:bg-ok data-[state=dsp]:bg-ok data-[state=off]:bg-ink-3',
          )}
        />
        <span
          ref={latencyRef}
          data-level="ok"
          className="ml-0.5 font-mono text-[12px] font-medium text-ink tabular data-[level=warn]:text-warn data-[level=danger]:text-danger"
        >
          {active ? '--' : '--'}
        </span>
        <span className="text-ink-3">ms</span>
        <span className="mx-0.5 h-3 w-px bg-line" />
        <span ref={aiRef} data-state="sleep" className="min-w-[33px] leading-none text-ink-2">
          {aiText ?? (bypass ? '原声' : aiEnabled ? '休眠' : '处理')}
        </span>
      </div>
    </Tooltip>
  );
}
