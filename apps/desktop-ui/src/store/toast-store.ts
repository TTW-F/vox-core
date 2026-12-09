import { createStore } from './create-store';

export type ToastTone = 'info' | 'ok' | 'warn' | 'danger';

export interface ToastItem {
  id: number;
  title: string;
  description?: string;
  tone: ToastTone;
}

interface ToastState {
  items: ToastItem[];
}

/** docs/UI_DESIGN.md §1.2: at most two toasts on screen, 3000 ms lifetime. */
const MAX_VISIBLE = 2;

export const toastStore = createStore<ToastState>({ items: [] });

let nextId = 1;

export function pushToast(toast: Omit<ToastItem, 'id'>): void {
  const item: ToastItem = { ...toast, id: nextId };
  nextId += 1;
  toastStore.set((state) => ({ items: [...state.items, item].slice(-MAX_VISIBLE) }));
}

export function dismissToast(id: number): void {
  toastStore.set((state) => ({ items: state.items.filter((item) => item.id !== id) }));
}
