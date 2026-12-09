import * as ToastPrimitive from '@radix-ui/react-toast';
import { CircleCheck, CircleX, Info, TriangleExclamationPoint, X } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { cn } from '@/lib/cn';
import { toastLifetime, type ToastItem, type ToastTone } from '@/store/toast-store';

export const ToastProvider = ToastPrimitive.Provider;

const FOCUS_RING =
  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/45 focus-visible:ring-offset-1 focus-visible:ring-offset-panel';

/**
 * Floating feedback lives under the top bar, never over the bottom Dock: the
 * master switch is the one control a player reaches for mid-match.
 */
const TONE_STYLE: Record<ToastTone, { icon: LucideIcon; bar: string; iconClass: string; border: string }> = {
  info: { icon: Info, bar: 'bg-ink-3', iconClass: 'text-ink-2', border: 'border-line-strong' },
  ok: { icon: CircleCheck, bar: 'bg-ok', iconClass: 'text-ok', border: 'border-ok/25' },
  warn: { icon: TriangleExclamationPoint, bar: 'bg-warn', iconClass: 'text-warn', border: 'border-warn/30' },
  danger: { icon: CircleX, bar: 'bg-danger', iconClass: 'text-danger', border: 'border-danger/30' },
};

export function ToastViewport() {
  return (
    <ToastPrimitive.Viewport className="pointer-events-none fixed top-14 right-4 z-[60] flex w-[340px] max-w-[calc(100vw-32px)] flex-col gap-2 outline-none" />
  );
}

export function ToastCard({ item, onDismiss }: { item: ToastItem; onDismiss: (id: number) => void }) {
  const tone = TONE_STYLE[item.tone];
  const Icon = tone.icon;
  const action = item.action;

  return (
    <ToastPrimitive.Root
      duration={toastLifetime(item.tone)}
      onOpenChange={(open) => {
        if (!open) onDismiss(item.id);
      }}
      className={cn(
        'toast-panel pointer-events-auto relative flex w-full items-start gap-2.5 overflow-hidden rounded-card border bg-panel py-2.5 pr-1 pl-3 shadow-[0_10px_28px_-12px_rgba(24,24,27,0.28)]',
        tone.border,
      )}
    >
      <span aria-hidden="true" className={cn('absolute inset-y-0 left-0 w-[3px]', tone.bar)} />

      <Icon className={cn('mt-[3px] h-4 w-4 shrink-0', tone.iconClass)} strokeWidth={1.75} />

      <div className="min-w-0 flex-1 py-0.5">
        <ToastPrimitive.Title className="text-[13px] leading-[1.35] font-semibold text-ink">
          {item.title}
        </ToastPrimitive.Title>
        {item.description !== undefined && (
          <ToastPrimitive.Description className="mt-0.5 text-[12px] leading-[1.5] break-words text-ink-2">
            {item.description}
          </ToastPrimitive.Description>
        )}
        {action !== undefined && (
          <button
            type="button"
            onClick={() => {
              action.onClick();
              onDismiss(item.id);
            }}
            className={cn(
              'mt-2 inline-flex h-6 items-center rounded-ctl border border-line-strong bg-raised px-2 text-[11px] font-medium text-ink transition-colors duration-100 hover:border-ink-3 hover:bg-panel',
              FOCUS_RING,
            )}
          >
            {action.label}
          </button>
        )}
      </div>

      <ToastPrimitive.Close
        aria-label="关闭提示"
        className={cn(
          'inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-ctl text-ink-3 transition-colors duration-100 hover:bg-raised hover:text-ink',
          FOCUS_RING,
        )}
      >
        <X className="h-3.5 w-3.5" strokeWidth={1.75} />
      </ToastPrimitive.Close>
    </ToastPrimitive.Root>
  );
}
