import { useSyncExternalStore } from 'react';
import { engineStore, type EngineStoreState } from './engine-store';
import { toastStore } from './toast-store';

/**
 * Selector must be a stable function returning a stable value; derive objects
 * with `useMemo` in the component instead of inside the selector.
 */
export function useEngine<T>(selector: (state: EngineStoreState) => T): T {
  return useSyncExternalStore(engineStore.subscribe, () => selector(engineStore.get()));
}

export function useToasts() {
  return useSyncExternalStore(
    toastStore.subscribe,
    () => toastStore.get().items,
  );
}

export const selectSnapshot = (state: EngineStoreState) => state.snapshot;
export const selectConnection = (state: EngineStoreState) => state.connection;
export const selectFault = (state: EngineStoreState) => state.fault;
