import { useRef } from 'react';
import { cn } from '@/lib/cn';
import { VAD_LABELS } from '@/ipc/protocol';
import { useTelemetry } from '@/telemetry/use-telemetry';

const CHIP =
  'inline-flex h-5 items-center rounded-badge border px-1.5 text-[11px] leading-none font-medium transition-colors duration-100';

/** Live gate + AI-thread state, written to data attributes from telemetry. */
export function VadStatus({ aiEnabled }: { aiEnabled: boolean }) {
  const vadRef = useRef<HTMLSpanElement>(null);
  const aiRef = useRef<HTMLSpanElement>(null);
  const last = useRef({ vad: '', ai: '' });

  useTelemetry((tick) => {
    const vad = vadRef.current;
    if (vad !== null && last.current.vad !== tick.vad_state) {
      vad.dataset.state = tick.vad_state;
      vad.textContent = VAD_LABELS[tick.vad_state];
      last.current.vad = tick.vad_state;
    }
    if (!aiEnabled) return;
    const ai = aiRef.current;
    const aiState = tick.ai_sleeping ? 'sleep' : 'run';
    if (ai !== null && last.current.ai !== aiState) {
      ai.dataset.state = aiState;
      ai.textContent = tick.ai_sleeping ? '休眠中' : '推理中';
      last.current.ai = aiState;
    }
  });

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center justify-between">
        <span className="text-[12px] text-ink-2">说话检测</span>
        <span
          ref={vadRef}
          data-state="Silence"
          className={cn(
            CHIP,
            'border-line bg-raised text-ink-3',
            'data-[state=Speech]:border-ok/25 data-[state=Speech]:bg-ok-soft data-[state=Speech]:text-ok',
            'data-[state=Hangover]:border-warn/25 data-[state=Hangover]:bg-warn-soft data-[state=Hangover]:text-warn',
          )}
        >
          静音
        </span>
      </div>
      <div className="flex items-center justify-between">
        <span className="text-[12px] text-ink-2">变声引擎</span>
        {aiEnabled ? (
          <span
            ref={aiRef}
            data-state="sleep"
            className={cn(
              CHIP,
              'border-warn/25 bg-warn-soft text-warn',
              'data-[state=run]:border-ok/25 data-[state=run]:bg-ok-soft data-[state=run]:text-ok',
            )}
          >
            休眠中
          </span>
        ) : (
          <span className={cn(CHIP, 'border-line bg-raised text-ink-3')}>未启用</span>
        )}
      </div>
    </div>
  );
}
