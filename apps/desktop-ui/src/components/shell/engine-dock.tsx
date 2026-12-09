import { useEffect, useRef, useState } from 'react';
import { Headphones, Volume2 } from 'lucide-react';
import { Switch } from '@/components/ui/switch';
import { Slider } from '@/components/ui/slider';
import { Tooltip } from '@/components/ui/tooltip';
import { dbToMeterScale, formatSigned, rmsToDb } from '@/lib/format';
import { cn } from '@/lib/cn';
import type { EndpointRouting, VoiceAsset } from '@/ipc/protocol';
import { runCommand, setBypass, updatePitchTrim } from '@/store/engine-actions';
import { selectSnapshot, useEngine } from '@/store/use-engine';
import { useTelemetry } from '@/telemetry/use-telemetry';
import { VoiceBadge } from '@/components/voices/voice-badge';

const BARS = 16;

function DockWave({ active }: { active: boolean }) {
  const refs = useRef<(HTMLSpanElement | null)[]>([]);
  const last = useRef(0);
  const idle = useRef(false);

  useTelemetry((tick) => {
    const now = performance.now();
    if (now - last.current < 60 && idle.current === (tick.vad_state === 'Silence')) return;
    last.current = now;
    const speaking = tick.vad_state !== 'Silence';
    idle.current = !speaking;
    const level = dbToMeterScale(rmsToDb(tick.input_rms));
    refs.current.forEach((element, index) => {
      if (element === null) return;
      const shape = 0.45 + Math.abs(Math.sin(now / 120 + index * 0.8)) * 0.55;
      const scale = speaking ? Math.max(0.32, Math.min(1, level * shape * 1.25)) : 0.38;
      element.style.transform = `scaleY(${scale.toFixed(3)})`;
    });
  }, active);

  return (
    <div className="flex h-7 w-[88px] shrink-0 items-center gap-[2px]" aria-hidden="true">
      {Array.from({ length: BARS }, (_, index) => (
        <span
          key={index}
          ref={(element) => {
            refs.current[index] = element;
          }}
          className="min-w-[2px] flex-1 origin-center rounded-full bg-signal transition-transform duration-75"
          style={{ height: `${10 + ((index * 7) % 16)}px`, opacity: active ? 0.72 : 0.28 }}
        />
      ))}
    </div>
  );
}

function DockPitch({ voice, bypass }: { voice: VoiceAsset | null; bypass: boolean }) {
  const [draft, setDraft] = useState(voice?.default_pitch_shift_semitones ?? 0);
  const disabled = voice === null || bypass || voice.model_kind === 'Bypass';

  useEffect(() => {
    setDraft(voice?.default_pitch_shift_semitones ?? 0);
  }, [voice?.voice_id, voice?.default_pitch_shift_semitones]);

  const commit = (value: number) => {
    if (voice === null || disabled) return;
    setDraft(value);
    if (value !== voice.default_pitch_shift_semitones) void updatePitchTrim(voice.voice_id, value);
  };

  return (
    <div className={cn('flex w-[148px] shrink-0 flex-col gap-1', disabled && 'opacity-45')}>
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[10px] tracking-[0.03em] text-ink-3">音高</span>
        <span className="font-mono text-[10px] text-ink-2 tabular">{formatSigned(draft, 1, 'st')}</span>
      </div>
      <div onDoubleClick={() => commit(0)} title="双击归零">
        <Slider
          value={draft}
          min={-12}
          max={12}
          step={0.5}
          origin="center"
          disabled={disabled}
          ariaLabel="快速音高微调"
          onValueChange={setDraft}
          onValueCommit={commit}
        />
      </div>
    </div>
  );
}

/**
 * Shared bottom control deck. It is the only place with a master voice switch:
 * current voice, live input wave, pitch trim, monitor, and the one big gate.
 */
export function EngineDock() {
  const snapshot = useEngine(selectSnapshot);
  const activeVoice =
    snapshot?.voices.find((voice) => voice.voice_id === snapshot.active_voice_id) ?? null;
  const bypass = snapshot?.bypass ?? false;
  const running = snapshot?.run_state === 'Running';
  const aiVoice = snapshot?.capabilities.ai_voice ?? false;
  const monitorId = snapshot?.routing.monitor_id ?? null;
  const renders = snapshot?.endpoints.filter((endpoint) => endpoint.flow === 'Render') ?? [];
  const monitorAvailable = renders.length > 0 && (snapshot?.capabilities.monitor ?? false);

  const setMonitor = (enabled: boolean) => {
    if (snapshot === null) return;
    const defaultRender = renders.find((endpoint) => endpoint.is_default) ?? renders[0];
    if (enabled && defaultRender === undefined) return;
    const routing: EndpointRouting = {
      ...snapshot.routing,
      monitor_id: enabled ? defaultRender?.id ?? null : null,
    };
    void runCommand({ op: 'SelectEndpoints', ...routing }, (state) => ({ ...state, routing }));
  };

  return (
    <footer className="z-20 flex h-16 shrink-0 items-center gap-3 border-t border-line bg-panel px-4">
      <div className="flex min-w-0 items-center gap-2.5">
        <VoiceBadge
          voiceId={activeVoice?.voice_id ?? '__bypass__'}
          displayName={activeVoice?.display_name ?? '原声直通'}
          size="sm"
        />
        <div className="min-w-0">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-[12px] font-semibold text-ink">
              {activeVoice?.display_name ?? '原声直通'}
            </span>
            <span
              className="h-1.5 w-1.5 shrink-0 rounded-full"
              style={{ backgroundColor: running && !bypass ? '#f97316' : '#a1a1aa' }}
            />
          </div>
          <div className="mt-0.5 text-[9px] leading-none tracking-[0.04em] text-ink-3">
            {activeVoice === null ? '原声直通' : bypass ? '当前原声' : aiVoice ? '变声已开启' : '声音处理'}
          </div>
        </div>
        <DockWave active={running} />
      </div>

      <div className="mx-1 hidden h-8 w-px shrink-0 bg-line sm:block" />

      <div className="flex shrink-0 items-center gap-3">
        <DockPitch voice={activeVoice} bypass={bypass} />
        <Tooltip
          label={monitorAvailable ? '一键开关耳返监听' : '请先在设备与性能页选择耳返耳机'}
          side="top"
        >
          <div className="flex h-9 shrink-0 items-center gap-1.5 rounded-full border border-line bg-raised px-2.5">
            <Headphones className="h-3.5 w-3.5 text-ink-3" strokeWidth={1.75} />
            <span className="hidden text-[10px] text-ink-2 lg:inline">耳返</span>
            <Switch
              checked={monitorId !== null}
              disabled={!monitorAvailable || snapshot === null}
              onCheckedChange={setMonitor}
              ariaLabel="耳返监听"
              size="sm"
            />
          </div>
        </Tooltip>
      </div>

      <div className="ml-auto flex shrink-0 items-center">
        <Tooltip
          label={
            snapshot === null
              ? '引擎未连接，总开关不可用'
              : bypass
                ? aiVoice
                  ? '当前输出原声，点击开启变声'
                  : '当前原声直通，点击开启声音处理'
                : aiVoice
                  ? '点击关闭变声，输出原声'
                  : '点击关闭声音处理，输出原声'
          }
          side="top"
        >
          <div
            data-on={!bypass}
            data-disabled={snapshot === null}
            className={cn(
              'flex h-11 items-center gap-3 rounded-full border py-1 pr-1.5 pl-3.5 transition-colors duration-100',
              'data-[on=true]:border-signal/40 data-[on=true]:bg-signal-soft',
              'data-[on=false]:border-line data-[on=false]:bg-panel',
              'data-[disabled=true]:opacity-50',
            )}
          >
            <div className="leading-none">
              <div className="text-[11px] font-semibold whitespace-nowrap text-ink">变声总闸</div>
              <div className="mt-1 flex items-center gap-1 text-[9px] leading-none text-ink-3">
                <Volume2 className="h-2.5 w-2.5" strokeWidth={1.75} />
                {bypass ? '原声直通' : aiVoice ? '变声开启' : '声音处理'}
              </div>
            </div>
            <Switch
              checked={!bypass}
              disabled={snapshot === null}
              onCheckedChange={(next) => void setBypass(!next)}
              ariaLabel="变声总闸"
              tone="signal"
              size="lg"
            />
          </div>
        </Tooltip>
      </div>
    </footer>
  );
}
