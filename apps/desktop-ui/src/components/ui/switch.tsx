import * as SwitchPrimitive from '@radix-ui/react-switch';
import { cn, FOCUS_RING } from '@/lib/cn';

export interface SwitchProps {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
  id?: string;
  ariaLabel?: string;
  /** Graphite for routing/config switches; orange only for the master voice gate. */
  tone?: 'graphite' | 'signal';
  size?: 'sm' | 'md' | 'lg';
}

const TRACK: Record<NonNullable<SwitchProps['size']>, string> = {
  sm: 'h-4 w-7',
  md: 'h-5 w-9',
  lg: 'h-7 w-12',
};

const THUMB: Record<NonNullable<SwitchProps['size']>, string> = {
  sm: 'h-3 w-3 translate-x-[2px] data-[state=checked]:translate-x-[14px]',
  md: 'h-4 w-4 translate-x-[2px] data-[state=checked]:translate-x-[18px]',
  lg: 'h-6 w-6 translate-x-[2px] data-[state=checked]:translate-x-[24px]',
};

/** Physical toggle; graphite by default, sound-wave orange for the master gate. */
export function Switch({
  checked,
  onCheckedChange,
  disabled,
  id,
  ariaLabel,
  tone = 'graphite',
  size = 'md',
}: SwitchProps) {
  return (
    <SwitchPrimitive.Root
      id={id}
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      aria-label={ariaLabel}
      className={cn(
        'relative shrink-0 cursor-pointer rounded-full border border-transparent transition-colors duration-100 disabled:cursor-not-allowed disabled:opacity-45',
        TRACK[size],
        tone === 'signal'
          ? 'bg-line-strong hover:bg-[#c9c9d1] data-[state=checked]:bg-signal data-[state=checked]:hover:bg-signal-hover'
          : 'bg-line-strong hover:bg-[#c9c9d1] data-[state=checked]:bg-accent data-[state=checked]:hover:bg-accent-hover',
        FOCUS_RING,
      )}
    >
      <SwitchPrimitive.Thumb
        className={cn(
          'pointer-events-none block rounded-full bg-white shadow-[0_1px_2px_rgba(24,24,27,0.22)] transition-transform duration-100',
          THUMB[size],
        )}
      />
    </SwitchPrimitive.Root>
  );
}
