import { describe, expect, it } from 'vitest';
import { IDLE_TICK, TelemetryBus, type TelemetryTick } from './bus';
import { buildBindings, findConflict } from '@/store/hotkeys';
import type { HotkeyBinding, VoiceAsset } from '@/ipc/protocol';

const tick: TelemetryTick = { ...IDLE_TICK, input_rms: 0.2, vad_state: 'Speech', ai_sleeping: false };

describe('telemetry bus', () => {
  it('replays the latest tick to new subscribers', () => {
    const bus = new TelemetryBus();
    bus.publish(tick);
    const seen: TelemetryTick[] = [];
    const dispose = bus.subscribe((value) => seen.push(value));
    expect(seen).toEqual([tick]);
    dispose();
  });

  it('fans out to every subscriber and stops after dispose', () => {
    const bus = new TelemetryBus();
    let a = 0;
    let b = 0;
    const disposeA = bus.subscribe(() => {
      a += 1;
    });
    bus.subscribe(() => {
      b += 1;
    });
    bus.publish(tick);
    disposeA();
    bus.publish(tick);
    // Both listeners saw the replay on subscribe plus the first publish; only
    // the surviving listener saw the second one.
    expect(a).toBe(2);
    expect(b).toBe(3);
    expect(bus.listenerCount).toBe(1);
  });
});

const voices: VoiceAsset[] = [
  {
    schema_version: 1,
    voice_id: 'v1',
    display_name: '清亮女声',
    model_kind: 'MeanVc2',
    embedding_dim: 256,
    default_pitch_shift_semitones: 0,
    hotkey: 'Ctrl+Alt+1',
    built_in: true,
    reference_seconds: 6,
  },
  {
    schema_version: 1,
    voice_id: 'v2',
    display_name: '少年音',
    model_kind: 'Llvc',
    embedding_dim: 256,
    default_pitch_shift_semitones: 0,
    hotkey: null,
    built_in: true,
    reference_seconds: 7,
  },
];

describe('hotkey bindings', () => {
  it('always emits the three global slots plus bound voices', () => {
    const bindings = buildBindings(voices, []);
    expect(bindings.filter((item) => item.voice_id === null)).toHaveLength(3);
    expect(bindings.filter((item) => item.action === 'SelectVoice')).toHaveLength(1);
  });

  it('keeps an existing global accelerator', () => {
    const existing: HotkeyBinding[] = [
      { action: 'ToggleBypass', accelerator: 'Ctrl+Alt+B', voice_id: null },
    ];
    expect(buildBindings(voices, existing)[0]?.accelerator).toBe('Ctrl+Alt+B');
  });

  it('reports who already owns an accelerator', () => {
    const bindings = buildBindings(voices, [
      { action: 'ToggleBypass', accelerator: 'Ctrl+Alt+V', voice_id: null },
    ]);
    const self: HotkeyBinding = { action: 'NextVoice', accelerator: '', voice_id: null };
    expect(findConflict(bindings, 'Ctrl+Alt+V', self, voices)).toBe('开关变声');
    expect(findConflict(bindings, 'Ctrl+Alt+9', self, voices)).toBeNull();
    expect(findConflict(bindings, 'Ctrl+Alt+V', { action: 'ToggleBypass', accelerator: '', voice_id: null }, voices)).toBeNull();
  });

  it('names the voice that owns a taken accelerator', () => {
    const bindings = buildBindings(voices, []);
    const self: HotkeyBinding = { action: 'ToggleWalkieTalkie', accelerator: '', voice_id: null };
    expect(findConflict(bindings, 'Ctrl+Alt+1', self, voices)).toBe('切换到「清亮女声」');
  });
});
