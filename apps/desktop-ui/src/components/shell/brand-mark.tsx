import { cn } from '@/lib/cn';

/** Four-stroke waveform glyph; the tallest stroke is the "core". */
export function BrandMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={cn('h-4 w-4', className)} aria-hidden="true">
      <rect x="0.5" y="6" width="2.5" height="4" rx="1.25" fill="currentColor" opacity="0.45" />
      <rect x="4.25" y="3.5" width="2.5" height="9" rx="1.25" fill="currentColor" opacity="0.7" />
      <rect x="8" y="1" width="2.5" height="14" rx="1.25" fill="currentColor" />
      <rect x="11.75" y="4.5" width="2.5" height="7" rx="1.25" fill="currentColor" opacity="0.7" />
    </svg>
  );
}
