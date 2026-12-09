import { createStore } from './create-store';

export type ToastTone = 'info' | 'ok' | 'warn' | 'danger';

/** One inline remedy; only errors the player can retry right here carry one. */
export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface ToastItem {
  id: number;
  title: string;
  description?: string;
  tone: ToastTone;
  action?: ToastAction;
}

interface ToastState {
  items: ToastItem[];
}

/** docs/UI_DESIGN.md §1.2: at most two toasts on screen. */
const MAX_VISIBLE = 2;

/** Success is just a glance; failures need time to be read and acted on. */
const LIFETIME_MS: Record<ToastTone, number> = { info: 3000, ok: 3000, warn: 5000, danger: 5000 };

/** A flapping pipe must not repeat the same line over and over. */
const DEDUPE_WINDOW_MS = 2000;

const RANK: Record<ToastTone, number> = { info: 0, ok: 1, warn: 2, danger: 3 };

export const toastStore = createStore<ToastState>({ items: [] });

let nextId = 1;
let lastSignature = '';
let lastPushedAt = Number.NEGATIVE_INFINITY;

export function toastLifetime(tone: ToastTone): number {
  return LIFETIME_MS[tone];
}

function signatureOf(toast: Omit<ToastItem, 'id'>): string {
  return `${toast.tone}|${toast.title}|${toast.description ?? ''}`;
}

export function pushToast(toast: Omit<ToastItem, 'id'>): void {
  const now = Date.now();
  const signature = signatureOf(toast);
  if (signature === lastSignature && now - lastPushedAt < DEDUPE_WINDOW_MS) return;
  lastSignature = signature;
  lastPushedAt = now;

  const item: ToastItem = { ...toast, id: nextId };
  nextId += 1;

  toastStore.set((state) => {
    const existing = state.items;
    if (existing.length >= MAX_VISIBLE) {
      const weakest = existing.reduce((rank, entry) => Math.min(rank, RANK[entry.tone]), Infinity);
      // A burst of confirmations must never push a failure off screen: when the
      // board is already full of more important cards, the new one is dropped.
      if (RANK[item.tone] <= weakest) return state;

      let drop = 0;
      let weakestRank = Number.POSITIVE_INFINITY;
      existing.forEach((entry, index) => {
        const rank = RANK[entry.tone];
        if (rank < weakestRank) {
          weakestRank = rank;
          drop = index;
        }
      });
      return { items: [...existing.slice(0, drop), ...existing.slice(drop + 1), item] };
    }
    return { items: [...existing, item] };
  });
}

export function dismissToast(id: number): void {
  toastStore.set((state) => ({ items: state.items.filter((item) => item.id !== id) }));
}
