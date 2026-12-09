import { useCallback, useEffect, useRef } from 'react';
import { cn } from '@/lib/cn';
import { formatSigned, rmsToDb } from '@/lib/format';
import { MODEL_LABELS, VAD_LABELS, type EngineSnapshot } from '@/ipc/protocol';
import { engineStore } from '@/store/engine-store';
import { selectSnapshot, useEngine } from '@/store/use-engine';
import { telemetryBus, type TelemetryTick } from '@/telemetry/bus';
import { useTelemetry } from '@/telemetry/use-telemetry';

type NodeState = 'idle' | 'on' | 'sleep' | 'off';

interface ChainNode {
  id: string;
  title: string;
  state: NodeState;
  detail: string;
}

const DETAIL_INTERVAL_MS = 100;

/**
 * The real 4-thread pipeline, drawn as one rail. Every node reports something
 * true about the running engine — gate, AI sleep, bypass — instead of being
 * decorative chrome.
 */
function computeNodes(tick: TelemetryTick, snapshot: EngineSnapshot): ChainNode[] {
  const inputDb = rmsToDb(tick.input_rms);
  const outputDb = rmsToDb(tick.output_rms);
  const bypass = snapshot.bypass;
  const gateOpen = tick.vad_state !== 'Silence';
  const input = snapshot.endpoints.find((endpoint) => endpoint.id === snapshot.routing.input_id);
  const outputName =
    snapshot.endpoints.find((endpoint) => endpoint.id === snapshot.routing.output_id)?.name ?? '未选择';
  const inputDetail =
    input === undefined
      ? '未选择'
      : `${Math.round(input.sample_rate / 1000)} kHz · ${input.channels}ch`;

  return [
    { id: 'mic', title: '麦克风', state: inputDb > -50 ? 'on' : 'idle', detail: inputDetail },
    {
      id: 'gain',
      title: '输入增益',
      state: snapshot.dsp.input_gain_db !== 0 ? 'on' : 'idle',
      detail: formatSigned(snapshot.dsp.input_gain_db, 1, 'dB'),
    },
    {
      id: 'denoise',
      title: '键盘降噪',
      state: !snapshot.dsp.denoise_enabled ? 'off' : gateOpen ? 'on' : 'idle',
      detail: snapshot.dsp.denoise_enabled ? '已开启' : '已关闭',
    },
    {
      id: 'vad',
      title: '静音门',
      state: !snapshot.dsp.vad_enabled
        ? 'off'
        : tick.vad_state === 'Speech'
          ? 'on'
          : tick.vad_state === 'Hangover'
            ? 'sleep'
            : 'idle',
      detail: snapshot.dsp.vad_enabled ? VAD_LABELS[tick.vad_state] : '已关闭',
    },
    {
      id: 'model',
      title: MODEL_LABELS[snapshot.inference.model],
      state: bypass ? 'off' : 'on',
      detail: bypass ? '原声直通' : snapshot.capabilities.ai_voice ? '变声中' : '原声直通',
    },
    {
      id: 'limiter',
      title: '限幅',
      state: bypass ? 'off' : outputDb > -3 ? 'on' : 'idle',
      detail: bypass ? '已旁路' : '软限幅',
    },
    { id: 'out', title: '虚拟麦克风', state: outputDb > -50 ? 'on' : 'idle', detail: outputName },
  ];
}

export function SignalChain({ compact = false }: { compact?: boolean }) {
  const nodeRefs = useRef<Record<string, HTMLDivElement | null>>({});
  const detailRefs = useRef<Record<string, HTMLSpanElement | null>>({});
  const linkRefs = useRef<Record<string, HTMLSpanElement | null>>({});
  const lastState = useRef<Record<string, string>>({});
  const lastDetail = useRef<Record<string, string>>({});
  const lastLink = useRef<Record<string, string>>({});
  const lastDetailAt = useRef(0);

  const apply = useCallback((tick: TelemetryTick) => {
    const snapshot = engineStore.get().snapshot;
    if (snapshot === null) return;
    const now = performance.now();
    const writeDetails = now - lastDetailAt.current >= DETAIL_INTERVAL_MS;
    if (writeDetails) lastDetailAt.current = now;

    const nodes = computeNodes(tick, snapshot);
    nodes.forEach((node, index) => {
      const element = nodeRefs.current[node.id];
      if (element !== null && element !== undefined && lastState.current[node.id] !== node.state) {
        element.dataset.state = node.state;
        lastState.current[node.id] = node.state;
      }
      const detail = detailRefs.current[node.id];
      if (
        detail !== null &&
        detail !== undefined &&
        lastDetail.current[node.id] !== node.detail &&
        (writeDetails || lastDetail.current[node.id] === undefined)
      ) {
        detail.textContent = node.detail;
        lastDetail.current[node.id] = node.detail;
      }
      if (index === 0) return;
      const link = linkRefs.current[node.id];
      const live = nodes[index - 1]?.state === 'on' ? 'true' : 'false';
      if (link !== null && link !== undefined && lastLink.current[node.id] !== live) {
        link.dataset.live = live;
        lastLink.current[node.id] = live;
      }
    });
  }, []);

  useTelemetry(apply);

  const snapshot = useEngine(selectSnapshot);
  const initial = snapshot === null ? [] : computeNodes(telemetryBus.current(), snapshot);

  // Re-apply after a config change lands, which can precede the next tick.
  useEffect(() => {
    apply(telemetryBus.current());
  });

  return (
    <div>
      <div className={cn('flex items-stretch', compact ? 'gap-0.5' : 'gap-1')}>
        {initial.map((node, index) => (
          <div key={node.id} className="flex min-w-0 flex-1 items-stretch gap-1">
            {index > 0 && (
              <span
                ref={(element) => {
                  linkRefs.current[node.id] = element;
                }}
                data-live="false"
                className={cn(
                  'shrink-0 self-center border-t border-line transition-colors duration-100 data-[live=true]:border-ok',
                  compact ? 'w-1' : 'w-1.5',
                )}
              />
            )}
            <div
              ref={(element) => {
                nodeRefs.current[node.id] = element;
              }}
              data-state={node.state}
              className={cn(
                'group flex min-w-0 flex-1 flex-col justify-center rounded-ctl border border-line bg-raised transition-colors duration-100',
                compact ? 'h-10 gap-0 px-1.5' : 'h-12 gap-0.5 px-2',
                'data-[state=on]:border-ok/45 data-[state=on]:bg-ok-soft',
                'data-[state=sleep]:border-warn/45 data-[state=sleep]:bg-warn-soft',
                'data-[state=off]:bg-panel data-[state=off]:opacity-50',
              )}
            >
              <div className="flex items-center gap-1.5">
                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-ink-3 transition-colors duration-100 group-data-[state=on]:bg-ok group-data-[state=sleep]:bg-warn" />
                <span
                  className={cn('truncate font-medium text-ink', compact ? 'text-[11px]' : 'text-[12px]')}
                >
                  {node.title}
                </span>
              </div>
              <span
                ref={(element) => {
                  detailRefs.current[node.id] = element;
                }}
                className="truncate pl-3 font-mono text-[10px] text-ink-3 tabular"
              >
                {node.detail}
              </span>
            </div>
          </div>
        ))}
      </div>
      <p className={cn('text-ink-3', compact ? 'mt-2 text-[10px] leading-snug' : 'mt-3 text-[11px] leading-relaxed')}>
        每个节点都来自正在运行的真实音频链；静音时电平归零、自动待机。变声引擎未启用时保持原声直通。
      </p>
    </div>
  );
}
