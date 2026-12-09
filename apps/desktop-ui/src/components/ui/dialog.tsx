import * as DialogPrimitive from '@radix-ui/react-dialog';
import { X } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn, FOCUS_RING } from '@/lib/cn';

export interface ModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  children: ReactNode;
  footer?: ReactNode;
  width?: 'sm' | 'md';
}

/** Dialog.Portal + Overlay (z-40) + Content (z-50). */
export function Modal({
  open,
  onOpenChange,
  title,
  description,
  children,
  footer,
  width = 'md',
}: ModalProps) {
  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-40 bg-ink/25" />
        <DialogPrimitive.Content
          className={cn(
            'fixed top-1/2 left-1/2 z-50 w-[calc(100vw-32px)] -translate-x-1/2 -translate-y-1/2 rounded-card border border-line-strong bg-white shadow-[0_18px_48px_-12px_rgba(24,24,27,0.3)] outline-none',
            width === 'sm' ? 'max-w-[360px]' : 'max-w-[460px]',
          )}
        >
          <header className="flex items-start justify-between gap-3 border-b border-line px-4 py-3">
            <div className="min-w-0">
              <DialogPrimitive.Title className="text-[14px] font-semibold text-ink">
                {title}
              </DialogPrimitive.Title>
              {description !== undefined && (
                <DialogPrimitive.Description className="mt-0.5 text-[12px] text-ink-2">
                  {description}
                </DialogPrimitive.Description>
              )}
            </div>
            <DialogPrimitive.Close asChild>
              <button
                type="button"
                aria-label="关闭"
                className={cn(
                  'inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-ctl text-ink-3 transition-colors duration-100 hover:bg-raised hover:text-ink',
                  FOCUS_RING,
                )}
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.75} />
              </button>
            </DialogPrimitive.Close>
          </header>
          <div className="px-4 py-3.5">{children}</div>
          {footer !== undefined && (
            <footer className="flex items-center justify-end gap-2 rounded-b-card border-t border-line bg-panel px-4 py-2.5">
              {footer}
            </footer>
          )}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
