import * as ToastPrimitive from '@radix-ui/react-toast';
import { cn } from '@/lib/cn';
import type { ToastItem, ToastTone } from '@/store/toast-store';

export const ToastProvider = ToastPrimitive.Provider;

const TONE_DOT: Record<ToastTone, string> = {
  info: 'bg-ink-3',
  ok: 'bg-ok',
  warn: 'bg-warn',
  danger: 'bg-danger',
};

export function ToastViewport() {
  return (
    <ToastPrimitive.Viewport className="pointer-events-none fixed right-4 bottom-20 z-[60] flex w-[320px] max-w-[calc(100vw-32px)] flex-col gap-2 outline-none" />
  );
}

export function ToastCard({ item, onDismiss }: { item: ToastItem; onDismiss: (id: number) => void }) {
  return (
    <ToastPrimitive.Root
      duration={3000}
      onOpenChange={(open) => {
        if (!open) onDismiss(item.id);
      }}
      className="pointer-events-auto flex items-start gap-2.5 rounded-card border border-line-strong bg-white p-3 shadow-[0_12px_32px_-10px_rgba(24,24,27,0.25)]"
    >
      <span className={cn('mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full', TONE_DOT[item.tone])} />
      <div className="min-w-0">
        <ToastPrimitive.Title className="text-[13px] font-medium text-ink">
          {item.title}
        </ToastPrimitive.Title>
        {item.description !== undefined && (
          <ToastPrimitive.Description className="mt-0.5 text-[12px] leading-snug text-ink-2">
            {item.description}
          </ToastPrimitive.Description>
        )}
      </div>
    </ToastPrimitive.Root>
  );
}
