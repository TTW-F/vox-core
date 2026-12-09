import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';

export type BadgeTone = 'neutral' | 'accent' | 'ok' | 'warn' | 'danger';

const TONES: Record<BadgeTone, string> = {
  neutral: 'border-line bg-raised text-ink-2',
  accent: 'border-accent/25 bg-accent-soft text-accent',
  ok: 'border-ok/25 bg-ok-soft text-ok',
  warn: 'border-warn/30 bg-warn-soft text-warn',
  danger: 'border-danger/25 bg-danger-soft text-danger',
};

export interface BadgeProps {
  tone?: BadgeTone;
  className?: string;
  children: ReactNode;
}

export function Badge({ tone = 'neutral', className, children }: BadgeProps) {
  return (
    <span
      className={cn(
        'inline-flex h-5 items-center rounded-badge border px-1.5 text-[11px] leading-none font-medium whitespace-nowrap',
        TONES[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

const CAP_SIZES = {
  sm: 'h-4 min-w-[14px] px-1 text-[10px]',
  md: 'h-5 min-w-[18px] px-1 text-[11px]',
} as const;

/** Renders an accelerator as individual key caps, e.g. Ctrl | Alt | 1. */
export function HotkeyCaps({
  accelerator,
  size = 'md',
  className,
}: {
  accelerator: string;
  size?: keyof typeof CAP_SIZES;
  className?: string;
}) {
  if (accelerator === '') {
    return <span className={cn('text-[11px] text-ink-3', className)}>未绑定</span>;
  }
  return (
    <span className={cn('inline-flex items-center gap-0.5', className)}>
      {accelerator.split('+').map((key) => (
        <kbd
          key={key}
          className={cn(
            'inline-flex items-center justify-center rounded-badge border border-line bg-panel font-mono leading-none text-ink-2',
            CAP_SIZES[size],
          )}
        >
          {key}
        </kbd>
      ))}
    </span>
  );
}
