import { ChevronDown } from 'lucide-react';
import type { ReactNode } from 'react';
import { Surface } from '@/components/ui/panel';
import { Tooltip } from '@/components/ui/tooltip';
import { formatSigned } from '@/lib/format';
import { cn, FOCUS_RING } from '@/lib/cn';
import type { DspConfig, EngineSnapshot } from '@/ipc/protocol';
import { runCommand } from '@/store/engine-actions';
import { selectSnapshot, useEngine } from '@/store/use-engine';
import { ParamSlider } from './param-slider';
import { SignalChain } from './signal-chain';
import { SignalScope } from '@/components/system/signal-scope';
import { ToggleRow } from './toggle-row';
import { VadStatus } from './vad-status';
import { DualMeter } from './dual-meter';

function updateDsp(snapshot: EngineSnapshot, patch: Partial<DspConfig>): void {
  const config = { ...snapshot.dsp, ...patch };
  void runCommand({ op: 'UpdateDspConfig', config }, (state) => ({ ...state, dsp: config }));
}

function matchesPreset(dsp: DspConfig, patch: Partial<DspConfig>): boolean {
  return (Object.keys(patch) as (keyof DspConfig)[]).every((key) => dsp[key] === patch[key]);
}

const PRESETS: { id: string; label: string; hint: string; patch: Partial<DspConfig> }[] = [
  {
    id: 'balanced',
    label: '平衡',
    hint: '默认：0 dB 增益、降噪开、阈值 0.45',
    patch: {
      input_gain_db: 0,
      output_gain_db: 0,
      denoise_enabled: true,
      vad_enabled: true,
      vad_prob_threshold: 0.45,
    },
  },
  {
    id: 'quiet',
    label: '安静房间',
    hint: '轻说话也能开门：输入 +6 dB、阈值 0.35',
    patch: { input_gain_db: 6, denoise_enabled: true, vad_enabled: true, vad_prob_threshold: 0.35 },
  },
  {
    id: 'keyboard',
    label: '键盘战场',
    hint: '压住机械键盘误触发：输入 -3 dB、阈值 0.60',
    patch: { input_gain_db: -3, denoise_enabled: true, vad_enabled: true, vad_prob_threshold: 0.6 },
  },
];

function CardHeader({ code, label, right }: { code: string; label: string; right?: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 border-b border-line pb-2.5">
      <div className="flex min-w-0 items-center gap-2">
        <span className="font-mono text-[9px] tracking-[0.1em] text-ink-3">{code}</span>
        <span className="h-1 w-1 rounded-full bg-line-strong" />
        <span className="truncate text-[11px] font-semibold tracking-[0.03em] text-ink-2">{label}</span>
      </div>
      {right}
    </div>
  );
}

export function MixerPage() {
  const snapshot = useEngine(selectSnapshot);
  if (snapshot === null) return null;

  const { dsp } = snapshot;
  const activeVoice = snapshot.voices.find((voice) => voice.voice_id === snapshot.active_voice_id) ?? null;
  const running = snapshot.run_state === 'Running';

  return (
    <div className="flex min-h-full flex-col gap-3">
      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_minmax(190px,26%)] items-stretch gap-3">
        <div className="flex min-w-0 flex-col gap-3">
          <Surface className="shrink-0 p-3.5">
            <CardHeader
              code="CH 01"
              label="声音处理"
              right={
                <span className="flex items-center gap-1.5 text-[10px] text-ink-3">
                  <span className={cn('h-1.5 w-1.5 rounded-full', running ? 'bg-signal' : 'bg-ink-3')} />
                  {running ? '使用中' : '待机'}
                </span>
              }
            />
            <div className="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-3">
              <ToggleRow
                label="键盘降噪"
                hint="滤掉机械键盘与鼠标点击"
                checked={dsp.denoise_enabled}
                onChange={(checked) => updateDsp(snapshot, { denoise_enabled: checked })}
              />
              <ToggleRow
                label="自动休眠"
                hint="不说话时自动待机，少占 CPU"
                checked={dsp.vad_enabled}
                onChange={(checked) => updateDsp(snapshot, { vad_enabled: checked })}
              />
              <ToggleRow
                label="对讲机音效"
                hint="带通与压缩，模拟手台质感"
                checked={dsp.walkie_talkie_enabled}
                onChange={(checked) => updateDsp(snapshot, { walkie_talkie_enabled: checked })}
              />
            </div>
          </Surface>

          <Surface className="flex min-h-0 flex-1 flex-col p-3.5">
            <CardHeader
              code="LEVEL"
              label="音量推子"
              right={
                <div className="flex flex-wrap items-center justify-end gap-1">
                  {PRESETS.map((preset) => {
                    const active = matchesPreset(dsp, preset.patch);
                    return (
                      <Tooltip key={preset.id} label={preset.hint} side="top">
                        <button
                          type="button"
                          aria-pressed={active}
                          onClick={() => updateDsp(snapshot, preset.patch)}
                          className={cn(
                            'h-5 rounded-[4px] border px-1.5 text-[9px] transition-colors duration-100',
                            active
                              ? 'border-accent bg-accent font-medium text-white'
                              : 'border-line bg-panel text-ink-2 hover:border-line-strong hover:text-ink',
                            FOCUS_RING,
                          )}
                        >
                          {preset.label}
                        </button>
                      </Tooltip>
                    );
                  })}
                </div>
              }
            />
            <div className="mt-3 grid min-h-0 flex-1 auto-rows-fr grid-cols-2 gap-2 min-[1180px]:grid-cols-4">
              <ParamSlider
                label="输入增益"
                hint="推高会连键盘声一起放大"
                value={dsp.input_gain_db}
                min={-24}
                max={24}
                step={0.5}
                origin="center"
                defaultValue={0}
                format={(value) => formatSigned(value, 1, 'dB')}
                onCommit={(value) => updateDsp(snapshot, { input_gain_db: value })}
              />
              <ParamSlider
                label="输出增益"
                hint="队友听到的音量"
                value={dsp.output_gain_db}
                min={-24}
                max={24}
                step={0.5}
                origin="center"
                defaultValue={0}
                format={(value) => formatSigned(value, 1, 'dB')}
                onCommit={(value) => updateDsp(snapshot, { output_gain_db: value })}
              />
              <ParamSlider
                label="音高微调"
                hint={activeVoice === null ? '先选一个音色' : `只改「${activeVoice.display_name}」`}
                value={activeVoice?.default_pitch_shift_semitones ?? 0}
                min={-12}
                max={12}
                step={0.5}
                origin="center"
                defaultValue={0}
                disabled={activeVoice === null || activeVoice.model_kind === 'Bypass'}
                format={(value) => formatSigned(value, 1, '')}
                unit="ST"
                onCommit={(value) => {
                  if (activeVoice === null) return;
                  void runCommand(
                    { op: 'UpdateVoiceTuning', voice_id: activeVoice.voice_id, pitch_shift_semitones: value },
                    (state) => ({
                      ...state,
                      voices: state.voices.map((voice) =>
                        voice.voice_id === activeVoice.voice_id
                          ? { ...voice, default_pitch_shift_semitones: value }
                          : voice,
                      ),
                    }),
                  );
                }}
              />
              <ParamSlider
                label="启停灵敏度"
                hint="越高越难触发说话"
                value={dsp.vad_prob_threshold}
                min={0.05}
                max={0.95}
                step={0.01}
                defaultValue={0.45}
                format={(value) => value.toFixed(2)}
                onCommit={(value) => updateDsp(snapshot, { vad_prob_threshold: value })}
              />
            </div>
          </Surface>
        </div>

        <div className="flex min-h-0 min-w-0 flex-col">
          <Surface className="flex min-h-0 flex-1 flex-col p-3.5">
            <CardHeader
              code="OUT"
              label="输出电平"
              right={<span className="text-[10px] text-ink-3">实时</span>}
            />
            <div className="mt-2.5 shrink-0 rounded-ctl border border-line bg-raised/60 px-3 py-2">
              <VadStatus aiEnabled={snapshot.capabilities.ai_voice} />
            </div>
            <div className="mt-3 min-h-0 flex-1">
              <DualMeter />
            </div>
          </Surface>
        </div>
      </div>

      <details className="group shrink-0 rounded-card border border-line bg-panel">
        <summary className="flex h-9 cursor-pointer list-none items-center gap-2 px-3 text-[11px] text-ink-2">
          <ChevronDown className="h-3 w-3 transition-transform duration-100 group-open:rotate-180" strokeWidth={1.75} />
          信号链诊断
          <span className="ml-auto text-[10px] text-ink-3">看每个处理环节是否在工作</span>
        </summary>
        <div className="border-t border-line px-3 py-2.5">
          <SignalChain compact />
        </div>
      </details>
      <SignalScope tall />
    </div>
  );
}
