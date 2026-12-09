import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';

export interface SectionProps {
  title: string;
  hint?: string;
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}

/** A labelled rule: the section title sits on a hairline instead of inside a box. */
export function Section({ title, hint, actions, className, children }: SectionProps) {
  return (
    <section className={cn('flex flex-col', className)}>
      <header className="flex h-8 items-center justify-between gap-3 border-b border-line">
        <div className="flex min-w-0 items-baseline gap-2">
          <h2 className="shrink-0 text-[11px] font-semibold tracking-[0.04em] text-ink-2">{title}</h2>
          {hint !== undefined && <span className="truncate text-[11px] text-ink-3">{hint}</span>}
        </div>
        {actions}
      </header>
      <div className="flex flex-col pt-2">{children}</div>
    </section>
  );
}

/** Raised surface used for hardware panels and grouped readouts. */
export function Surface({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <div
      className={cn(
        'rounded-card border border-line bg-panel shadow-[0_1px_2px_rgba(0,0,0,0.04)]',
        className,
      )}
    >
      {children}
    </div>
  );
}
