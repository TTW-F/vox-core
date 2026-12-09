import type { VadState } from '@/ipc/protocol';

/** Mirrors the frozen `TelemetryTick` engine event (docs/CONTRACTS.md §3). */
export interface TelemetryTick {
  input_rms: number;
  output_rms: number;
  vad_state: VadState;
  ai_sleeping: boolean;
  cpu_pct: number;
  infer_ms: number;
  latency_ms: number;
}

export const IDLE_TICK: TelemetryTick = {
  input_rms: 0,
  output_rms: 0,
  vad_state: 'Silence',
  ai_sleeping: true,
  cpu_pct: 0,
  infer_ms: 0,
  latency_ms: 0,
};

export type TelemetryListener = (tick: TelemetryTick) => void;

/**
 * Fan-out point for the 30 Hz telemetry stream.
 *
 * Deliberately outside React: nothing here ever touches component state, so a
 * tick costs one DOM style write per subscriber and zero re-renders
 * (docs/UI_DESIGN.md §4.3).
 */
export class TelemetryBus {  private readonly listeners = new Set<TelemetryListener>();
  private latest: TelemetryTick = IDLE_TICK;

  publish(tick: TelemetryTick): void {
    this.latest = tick;
    for (const listener of this.listeners) listener(tick);
  }

  subscribe(listener: TelemetryListener): () => void {
    this.listeners.add(listener);
    listener(this.latest);
    return () => {
      this.listeners.delete(listener);
    };
  }

  current(): TelemetryTick {
    return this.latest;
  }

  get listenerCount(): number {
    return this.listeners.size;
  }
}

export const telemetryBus = new TelemetryBus();
