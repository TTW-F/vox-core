import { useState, type ReactNode } from 'react';
import { ArrowRight, Cpu, Gauge, Headphones, Mic, RefreshCw } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Picker, type PickerOption } from '@/components/ui/picker';
import { Tooltip } from '@/components/ui/tooltip';
import { cn } from '@/lib/cn';
import type { AudioEndpoint, EndpointRouting, InferenceBackend } from '@/ipc/protocol';
import { runCommand } from '@/store/engine-actions';
import { pushToast } from '@/store/toast-store';
import { selectSnapshot, useEngine } from '@/store/use-engine';

const NONE = '__none__';

type ResponseMode = 'balanced' | 'fast';

/** Player-facing labels; the wire values stay `CpuOnly` / `GpuPreferred`. */
const BACKEND_OPTIONS: PickerOption[] = [
  { value: 'CpuOnly', label: '游戏护航（纯 CPU，默认）', meta: '不占显卡' },
  { value: 'GpuPreferred', label: '显卡加速（DirectML）', meta: '核显 / 独显' },
];

/** 120 ms is the balanced default; 40 ms is the competitive low-latency mode. */
const RESPONSE_OPTIONS: PickerOption[] = [
  { value: 'balanced', label: '均衡省电（默认）', meta: '120 ms' },
  { value: 'fast', label: '竞技极速', meta: '40 ms' },
];

const CHUNK_MS: Record<ResponseMode, number> = { balanced: 120, fast: 40 };

function toOption(endpoint: AudioEndpoint): PickerOption {
  const role = endpoint.flow === 'Loopback' ? '环回' : endpoint.flow === 'Capture' ? '采集' : '播放';
  const suffix = endpoint.flow === 'Loopback' ? '（环回）' : '';
  return {
    value: endpoint.id,
    label: `${endpoint.name}${suffix}${endpoint.is_default ? '（默认）' : ''}`,
    meta: `${role} · ${Math.round(endpoint.sample_rate / 1000)}k · ${endpoint.channels}ch`,
  };
}

function NodeShell({
  code,
  label,
  icon,
  children,
  className,
}: {
  code: string;
  label: string;
  icon: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        'flex min-h-[136px] min-w-0 flex-1 basis-[244px] flex-col gap-3 rounded-card border border-line bg-raised px-3 py-3',
        className,
      )}
    >
      <div className="flex items-center gap-1.5 border-b border-line pb-2">
        <span className="text-ink-3">{icon}</span>
        <span className="font-mono text-[9px] tracking-[0.08em] text-ink-3">{code}</span>
        <span className="h-1 w-1 rounded-full bg-line-strong" />
        <span className="truncate text-[11px] font-semibold text-ink">{label}</span>
      </div>
      <div className="flex min-h-0 flex-col gap-2">{children}</div>
    </div>
  );
}

function FieldLabel({ children }: { children: ReactNode }) {
  return <span className="text-[10px] leading-none text-ink-3">{children}</span>;
}

/** Compact stacked node used below 860 px; the signal path never crushes its pickers. */
function NarrowNode({
  label,
  icon,
  children,
}: {
  label: string;
  icon: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-start gap-3 rounded-ctl border border-line bg-raised px-3 py-2">
      <div className="flex w-[116px] shrink-0 items-center gap-1.5 pt-1">
        <span className="text-ink-3">{icon}</span>
        <span className="truncate text-[10px] font-semibold text-ink">{label}</span>
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">{children}</div>
    </div>
  );
}

/**
 * Horizontal, hardware-like signal path. The middle node owns the two player
 * choices: compute backend and response mode. Narrow windows wrap the nodes.
 */
export function DeviceRouting() {
  const snapshot = useEngine(selectSnapshot);
  const [refreshing, setRefreshing] = useState(false);
  const [backend, setBackend] = useState<InferenceBackend>(() =>
    snapshot?.inference.backend === 'GpuPreferred' ? 'GpuPreferred' : 'CpuOnly',
  );
  const [responseMode, setResponseMode] = useState<ResponseMode>('balanced');
  if (snapshot === null) return null;

  const captures = snapshot.endpoints
    .filter((endpoint) => endpoint.flow === 'Capture' || endpoint.flow === 'Loopback')
    .map(toOption);
  const renders = snapshot.endpoints.filter((endpoint) => endpoint.flow === 'Render').map(toOption);
  const aiVoice = snapshot.capabilities.ai_voice;
  const { inference, routing } = snapshot;
  const selectedBackend = inference.backend === 'GpuPreferred' ? 'GpuPreferred' : 'CpuOnly';
  const pendingBackend = backend !== selectedBackend;

  const apply = (patch: Partial<EndpointRouting>) => {
    const next = { ...routing, ...patch };
    void runCommand({ op: 'SelectEndpoints', ...next }, (state) => ({ ...state, routing: next }));
  };

  const applyBackend = (next: InferenceBackend) => {
    const previous = backend;
    setBackend(next);
    const config = { ...inference, backend: next, chunk_ms: CHUNK_MS[responseMode] };
    void runCommand({ op: 'UpdateInferenceConfig', config }, (state) => ({ ...state, inference: config })).then(
      (ok) => {
        if (!ok) setBackend(previous);
      },
    );
  };

  const applyResponseMode = (next: ResponseMode) => {
    const previous = responseMode;
    setResponseMode(next);
    const config = { ...inference, backend, chunk_ms: CHUNK_MS[next] };
    void runCommand({ op: 'UpdateInferenceConfig', config }, (state) => ({ ...state, inference: config })).then(
      (ok) => {
        if (!ok) setResponseMode(previous);
      },
    );
  };

  const refresh = async () => {
    setRefreshing(true);
    const ok = await runCommand({ op: 'ListDevices' });
    setRefreshing(false);
    pushToast({
      tone: ok ? 'ok' : 'danger',
      title: ok ? '设备列表已更新' : '设备刷新失败',
      description: ok ? undefined : '请检查设备连接后重试。',
    });
  };

  const outputName = snapshot.endpoints.find((endpoint) => endpoint.id === routing.output_id)?.name;

  return (
    <div className="flex min-h-0 flex-1 flex-col rounded-card border border-line bg-panel p-3 shadow-[0_1px_3px_rgba(0,0,0,0.05)] min-[860px]:p-4">
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-line pb-2 min-[860px]:pb-3">
        <div className="flex min-w-0 items-center gap-2">
          <span className="text-[11px] font-semibold text-ink">音频链路</span>
          <span className="hidden text-[10px] text-ink-3 sm:inline">从麦克风到队友，一眼看清</span>
        </div>
        <Tooltip label="重新扫描音频设备" side="top">
          <Button
            variant="ghost"
            className="h-6 px-1.5"
            onClick={() => void refresh()}
            disabled={refreshing}
            aria-label="刷新设备"
          >
            <RefreshCw className={cn('h-3 w-3', refreshing && 'animate-spin')} strokeWidth={1.75} />
          </Button>
        </Tooltip>
      </div>

      <div className="mt-3 hidden min-h-0 flex-1 flex-wrap items-stretch gap-2 min-[860px]:flex min-[860px]:flex-nowrap">
        <NodeShell code="IN" label="输入源" icon={<Mic className="h-3.5 w-3.5" strokeWidth={1.75} />}>
          <Picker
            value={routing.input_id}
            onValueChange={(value) => apply({ input_id: value })}
            options={captures}
            ariaLabel="音频输入源"
            placeholder="选择采集或环回"
            className="w-full"
          />
          <p className="text-[10px] leading-snug text-ink-3">麦克风，或系统/软件环回</p>
        </NodeShell>

        <span className="hidden shrink-0 items-center self-center text-line-strong min-[860px]:flex" aria-hidden="true">
          <ArrowRight className="h-4 w-4" strokeWidth={1.5} />
        </span>

        <NodeShell code="POWER" label="算力与模式" icon={<Cpu className="h-3.5 w-3.5" strokeWidth={1.75} />}>
          <div className="flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <FieldLabel>算力后端</FieldLabel>
              {pendingBackend && <span className="text-[9px] text-warn">重启后生效</span>}
            </div>
            <Picker
              value={backend}
              onValueChange={(value) => applyBackend(value as InferenceBackend)}
              options={BACKEND_OPTIONS}
              ariaLabel="算力后端"
              className="w-full"
            />
          </div>
          <div className="flex flex-col gap-1">
            <FieldLabel>响应模式</FieldLabel>
            <Picker
              value={responseMode}
              onValueChange={(value) => applyResponseMode(value as ResponseMode)}
              options={RESPONSE_OPTIONS}
              ariaLabel="响应模式"
              className="w-full"
            />
          </div>
          {!aiVoice && <span className="text-[9px] leading-snug text-ink-3">音色引擎接入后按此档位运行</span>}
        </NodeShell>

        <span className="hidden shrink-0 items-center self-center text-line-strong min-[860px]:flex" aria-hidden="true">
          <ArrowRight className="h-4 w-4" strokeWidth={1.5} />
        </span>

        <NodeShell code="OUT" label="虚拟声卡 / 耳返" icon={<Headphones className="h-3.5 w-3.5" strokeWidth={1.75} />}>
          <Picker
            value={routing.output_id}
            onValueChange={(value) => apply({ output_id: value })}
            options={renders}
            ariaLabel="目标虚拟声卡"
            placeholder="选择输出设备"
            className="w-full"
          />
          <Picker
            value={routing.monitor_id ?? NONE}
            onValueChange={(value) => apply({ monitor_id: value === NONE ? null : value })}
            options={renders}
            ariaLabel="耳返耳机"
            emptyValue={NONE}
            emptyLabel="耳返：不监听"
            className="w-full"
          />
          <div className="flex items-center gap-1.5 text-[10px] text-ink-3" title={outputName}>
            <Gauge className="h-3 w-3 shrink-0" strokeWidth={1.75} />
            <span className="truncate">队友听到：{outputName ?? '未选择'}</span>
          </div>
          <p className="text-[10px] leading-snug text-ink-3">
            输出只列播放设备；声卡的 Input 是录音口，不能作为输出。
          </p>
        </NodeShell>
      </div>

      <div className="mt-2 flex min-h-0 flex-1 flex-col gap-2 min-[860px]:hidden">
        <NarrowNode label="输入源" icon={<Mic className="h-3 w-3" strokeWidth={1.75} />}>
          <Picker
            value={routing.input_id}
            onValueChange={(value) => apply({ input_id: value })}
            options={captures}
            ariaLabel="音频输入源"
            placeholder="选择采集或环回"
            className="w-full"
          />
        </NarrowNode>

        <NarrowNode label="算力与模式" icon={<Cpu className="h-3 w-3" strokeWidth={1.75} />}>
          <div className="grid grid-cols-2 gap-2">
            <div className="flex min-w-0 flex-col gap-1">
              <div className="flex items-center justify-between gap-1">
                <FieldLabel>算力后端</FieldLabel>
                {pendingBackend && <span className="text-[8px] text-warn">重启后生效</span>}
              </div>
              <Picker
                value={backend}
                onValueChange={(value) => applyBackend(value as InferenceBackend)}
                options={BACKEND_OPTIONS}
                ariaLabel="算力后端"
                className="w-full"
              />
            </div>
            <div className="flex min-w-0 flex-col gap-1">
              <FieldLabel>响应模式</FieldLabel>
              <Picker
                value={responseMode}
                onValueChange={(value) => applyResponseMode(value as ResponseMode)}
                options={RESPONSE_OPTIONS}
                ariaLabel="响应模式"
                className="w-full"
              />
            </div>
          </div>
        </NarrowNode>

        <NarrowNode label="虚拟声卡 / 耳返" icon={<Headphones className="h-3 w-3" strokeWidth={1.75} />}>
          <div className="grid grid-cols-2 gap-2">
            <Picker
              value={routing.output_id}
              onValueChange={(value) => apply({ output_id: value })}
              options={renders}
              ariaLabel="目标虚拟声卡"
              placeholder="选择输出设备"
              className="w-full"
            />
            <Picker
              value={routing.monitor_id ?? NONE}
              onValueChange={(value) => apply({ monitor_id: value === NONE ? null : value })}
              options={renders}
              ariaLabel="耳返耳机"
              emptyValue={NONE}
              emptyLabel="耳返：不监听"
              className="w-full"
            />
          </div>
        </NarrowNode>
      </div>
    </div>
  );
}
