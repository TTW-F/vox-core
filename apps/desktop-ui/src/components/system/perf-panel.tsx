import { useRef, useState, type ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import { ConfirmDialog } from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Surface } from '@/components/ui/panel';
import { formatMs, formatPercent } from '@/lib/format';
import { INFERENCE_BACKEND_LABELS, type DspConfig } from '@/ipc/protocol';
import { telemetryBus, type TelemetryTick } from '@/telemetry/bus';
import { useTelemetry } from '@/telemetry/use-telemetry';
import { runCommand } from '@/store/engine-actions';
import { selectSnapshot, useEngine } from '@/store/use-engine';
import { pushToast } from '@/store/toast-store';

const DEFAULT_DSP: DspConfig = {
  input_gain_db: 0,
  output_gain_db: 0,
  denoise_enabled: true,
  walkie_talkie_enabled: false,
  vad_enabled: true,
  vad_prob_threshold: 0.45,
  vad_hangover_ms: 200,
  preroll_ms: 40,
};

function LiveValue({
  pick,
  format,
  active,
}: {
  pick: (tick: TelemetryTick) => number;
  format: (value: number) => string;
  active: boolean;
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const last = useRef('');

  useTelemetry((tick) => {
    const text = active ? format(pick(tick)) : '—';
    const node = ref.current;
    if (node !== null && text !== last.current) {
      node.textContent = text;
      last.current = text;
    }
  }, active);

  return (
    <span ref={ref} className="font-mono text-[12px] font-medium text-ink tabular">
      {active ? format(pick(telemetryBus.current())) : '—'}
    </span>
  );
}

function StatusItem({ label, alarm, children }: { label: string; alarm?: boolean; children: ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-2 border-line px-3 first:pl-0 last:border-r-0 last:pr-0 min-[700px]:border-r">
      <span className={alarm ? 'h-1.5 w-1.5 rounded-full bg-danger' : 'h-1.5 w-1.5 rounded-full bg-signal'} />
      <span className="text-[10px] whitespace-nowrap text-ink-3">{label}</span>
      {children}
    </div>
  );
}

function DetailRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 border-b border-line py-1.5 last:border-b-0">
      <span className="text-[10px] text-ink-3">{label}</span>
      <span className="font-mono text-[10px] text-ink-2 tabular">{children}</span>
    </div>
  );
}

/**
 * One redline strip for the numbers you actually watch mid-match; engineering
 * counters and inference internals live behind a closed-by-default disclosure.
 */
export function PerfPanel() {
  const snapshot = useEngine(selectSnapshot);
  const [confirmOpen, setConfirmOpen] = useState(false);
  if (snapshot === null) return null;

  const active = snapshot.run_state === 'Running';
  const reset = async () => {
    setConfirmOpen(false);
    const ok = await runCommand({ op: 'UpdateDspConfig', config: DEFAULT_DSP }, (state) => ({
      ...state,
      dsp: DEFAULT_DSP,
    }));
    if (ok) pushToast({ tone: 'ok', title: '已恢复默认参数' });
  };

  return (
    <>
      <Surface className="overflow-hidden">
        <div className="flex items-center justify-between gap-3 px-3.5 pt-3">
          <div className="flex items-center gap-2">
            <span className="font-mono text-[9px] tracking-[0.1em] text-ink-3">STATUS</span>
            <span className="h-1 w-1 rounded-full bg-line-strong" />
            <span className="text-[11px] font-semibold text-ink-2">性能状态</span>
          </div>
          <Button variant="ghost" className="h-6 px-1.5 text-[10px]" onClick={() => setConfirmOpen(true)}>
            恢复默认
          </Button>
        </div>

        <div className="mt-2.5 flex flex-wrap items-center gap-y-2 border-y border-line bg-raised/60 px-3.5 py-2">
          <StatusItem label="延迟">
            <LiveValue active={active} pick={(tick) => tick.latency_ms} format={formatMs} />
          </StatusItem>
          <StatusItem label="CPU">
            <LiveValue active={active} pick={(tick) => tick.cpu_pct} format={formatPercent} />
          </StatusItem>
          <StatusItem label="算力">
            <span className="text-[11px] font-medium text-ink">{INFERENCE_BACKEND_LABELS[snapshot.inference.backend]}</span>
            <span className="font-mono text-[10px] text-ink-3 tabular">独显 {snapshot.isolation.dgpu_pct}%</span>
          </StatusItem>
          <span className="ml-auto text-[9px] text-ink-3">端到端红线 300 ms</span>
        </div>

        <details className="group">
          <summary className="flex h-8 cursor-pointer list-none items-center gap-2 px-3.5 text-[10px] text-ink-3">
            <ChevronDown className="h-3 w-3 transition-transform duration-100 group-open:rotate-180" strokeWidth={1.75} />
            高级诊断
            <span className="ml-auto font-mono text-[9px]">P99 · RTF · COUNTERS</span>
          </summary>
          <div className="grid grid-cols-1 gap-x-5 border-t border-line px-3.5 py-2.5 sm:grid-cols-2">
            <div>
              <DetailRow label="推理 P99">
                {snapshot.capabilities.ai_voice ? formatMs(snapshot.metrics.p99_infer_ms) : '未启用'}
              </DetailRow>
              <DetailRow label="RTF">
                {snapshot.capabilities.ai_voice ? snapshot.metrics.rtf.toFixed(2) : '未启用'}
              </DetailRow>
              <DetailRow label="已推理分块">
                {snapshot.counters.chunks_processed.toLocaleString('en-US')}
              </DetailRow>
            </div>
            <div>
              <DetailRow label="输出欠载 / 采集溢出">
                {snapshot.counters.underruns} / {snapshot.counters.overruns}
              </DetailRow>
              <DetailRow label="已处理帧">{snapshot.counters.frames_processed.toLocaleString('en-US')}</DetailRow>
              <DetailRow label="推理后端 / 硬件隔离">
                {INFERENCE_BACKEND_LABELS[snapshot.inference.backend]}
                {snapshot.isolation.efficiency_cores_pinned ? ' · E-Core' : ''}
              </DetailRow>
            </div>
          </div>
        </details>
      </Surface>

      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title="恢复默认参数？"
        description="声音处理开关、增益与启停灵敏度会回到默认值。音色、音高微调和设备选择保持不变。"
        confirmLabel="恢复默认"
        onConfirm={() => void reset()}
      />
    </>
  );
}
