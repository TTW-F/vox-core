import type { EngineSnapshot } from '@/ipc/protocol';
import { createStore } from './create-store';

export type ConnectionState = 'connecting' | 'connected' | 'degraded' | 'fault';

export interface EngineStoreState {
  connection: ConnectionState;
  snapshot: EngineSnapshot | null;
  fault: { code: string; message: string } | null;
}

/**
 * Snapshot-level state only. The 30 Hz telemetry stream never lands here —
 * it flows through `telemetryBus` straight to the DOM.
 */
export const engineStore = createStore<EngineStoreState>({
  connection: 'connecting',
  snapshot: null,
  fault: null,
});
