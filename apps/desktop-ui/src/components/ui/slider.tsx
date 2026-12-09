import * as SliderPrimitive from '@radix-ui/react-slider';
import { cn, FOCUS_RING } from '@/lib/cn';

export interface SliderProps {
  value: number;
  min: number;
  max: number;
  step: number;
  onValueChange: (value: number) => void;
  onValueCommit?: (value: number) => void;
  disabled?: boolean;
  ariaLabel: string;
  /** `center` fills outward from the neutral point (bipolar gains). */
  origin?: 'start' | 'center';
}

/**
 * Physical fader: a wide track and a short rectangular thumb. Keyboard and
 * pointer behaviour stay on Radix; only the surface changed.
 */
export function Slider({
  value,
  min,
  max,
  step,
  onValueChange,
  onValueCommit,
  disabled,
  ariaLabel,
  origin = 'start',
}: SliderProps) {
  const ratio = (value - min) / (max - min);
  const neutral = (0 - min) / (max - min);
  const fillLeft = origin === 'center' ? Math.min(ratio, neutral) : 0;
  const fillRight = origin === 'center' ? 1 - Math.max(ratio, neutral) : 1 - ratio;

  return (
    <SliderPrimitive.Root
      className="relative flex h-5 w-full cursor-pointer touch-none items-center select-none data-[disabled]:cursor-not-allowed"
      value={[value]}
      min={min}
      max={max}
      step={step}
      disabled={disabled}
      aria-label={ariaLabel}
      onValueChange={(next) => onValueChange(next[0] ?? min)}
      onValueCommit={(next) => onValueCommit?.(next[0] ?? min)}
    >
      <SliderPrimitive.Track className="relative h-1.5 grow overflow-hidden rounded-full bg-line">
        {origin === 'center' ? (
          <>
            <div
              className="absolute inset-y-0 bg-accent"
              style={{ left: `${fillLeft * 100}%`, right: `${fillRight * 100}%` }}
            />
            <span className="absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-ink-3/50" aria-hidden="true" />
            <SliderPrimitive.Range className="hidden" />
          </>
        ) : (
          <SliderPrimitive.Range className="absolute h-full bg-accent" />
        )}
      </SliderPrimitive.Track>
      <SliderPrimitive.Thumb
        className={cn(
          'block h-5 w-3 rounded-[3px] border border-line-strong bg-panel shadow-[0_1px_2px_rgba(24,24,27,0.16)] transition-colors duration-100',
          'before:absolute before:inset-x-[4px] before:top-1/2 before:h-px before:-translate-y-1/2 before:bg-line-strong before:content-[""]',
          'relative hover:border-accent hover:bg-accent-soft data-[disabled]:opacity-45',
          FOCUS_RING,
        )}
      />
    </SliderPrimitive.Root>
  );
}
