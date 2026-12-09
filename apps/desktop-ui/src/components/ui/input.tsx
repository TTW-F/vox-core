import { forwardRef, type InputHTMLAttributes } from 'react';
import { cn, FOCUS_RING } from '@/lib/cn';

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(
  function Input({ className, ...rest }, ref) {
    return (
      <input
        ref={ref}
        className={cn(
          'h-8 w-full rounded-ctl border border-line bg-white px-2.5 text-[13px] text-ink transition-colors duration-100 placeholder:text-ink-3 hover:border-line-strong disabled:cursor-not-allowed disabled:opacity-45',
          FOCUS_RING,
          className,
        )}
        {...rest}
      />
    );
  },
);
