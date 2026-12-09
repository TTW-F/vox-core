import { useEffect, useRef } from 'react';
import { telemetryBus, type TelemetryTick } from './bus';

/**
 * Subscribes a leaf component to telemetry without re-rendering it.
 * The handler writes straight to the DOM (refs, data attributes).
 */
export function useTelemetry(handler: (tick: TelemetryTick) => void, enabled = true): void {
  const handlerRef = useRef(handler);

  useEffect(() => {
    handlerRef.current = handler;
  });

  useEffect(() => {
    if (!enabled) return;
    return telemetryBus.subscribe((tick) => {
      handlerRef.current(tick);
    });
  }, [enabled]);
}
