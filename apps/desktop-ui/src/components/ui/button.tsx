import { forwardRef, type ButtonHTMLAttributes } from 'react';
import { cn, FOCUS_RING } from '@/lib/cn';

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';
export type ButtonSize = 'sm' | 'md';

const VARIANTS: Record<ButtonVariant, string> = {
  primary: 'border-transparent bg-accent text-white hover:bg-accent-hover active:bg-accent-hover',
  secondary: 'border-line bg-white text-ink hover:border-line-strong hover:bg-raised',
  ghost: 'border-transparent bg-transparent text-ink-2 hover:bg-raised hover:text-ink',
  danger: 'border-danger/25 bg-danger-soft text-danger hover:border-danger/45 hover:bg-[#fde8e8]',
};

const SIZES: Record<ButtonSize, string> = {
  sm: 'h-8 px-3',
  md: 'h-9 px-3.5',
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'secondary', size = 'sm', className, type = 'button', ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={cn(
        'inline-flex shrink-0 items-center justify-center gap-1.5 rounded-ctl border text-[13px] font-medium whitespace-nowrap transition-colors duration-100 disabled:pointer-events-none disabled:opacity-45',
        VARIANTS[variant],
        SIZES[size],
        FOCUS_RING,
        className,
      )}
      {...rest}
    />
  );
});
