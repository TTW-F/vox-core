import * as RadixSelect from '@radix-ui/react-select';
import { Check, ChevronDown } from 'lucide-react';
import { cn, FOCUS_RING } from '@/lib/cn';

export interface PickerOption {
  value: string;
  label: string;
  meta?: string;
  disabled?: boolean;
}

export interface PickerProps {
  value: string | null;
  onValueChange: (value: string) => void;
  options: PickerOption[];
  ariaLabel: string;
  placeholder?: string;
  disabled?: boolean;
  /** Sentinel used for "no device" — the primitive cannot hold an empty string. */
  emptyValue?: string;
  emptyLabel?: string;
  /** Override the default 248 px trigger width, e.g. when inside a signal-chain node. */
  className?: string;
}

function PickerItem({ value, label, meta, disabled }: PickerOption) {
  return (
    <RadixSelect.Item
      value={value}
      disabled={disabled}
      className="relative flex h-8 cursor-pointer items-center gap-2 rounded-ctl pr-7 pl-2 text-[13px] text-ink outline-none select-none data-[highlighted]:bg-raised data-[disabled]:pointer-events-none data-[disabled]:text-ink-3"
    >
      <RadixSelect.ItemText>{label}</RadixSelect.ItemText>
      {meta !== undefined && (
        <span className="ml-auto font-mono text-[11px] text-ink-3 tabular">{meta}</span>
      )}
      <RadixSelect.ItemIndicator className="absolute right-2 inline-flex items-center">
        <Check className="h-3.5 w-3.5 text-accent" strokeWidth={2} />
      </RadixSelect.ItemIndicator>
    </RadixSelect.Item>
  );
}

/** Radix Select wrapper for device and engine choices. */
export function Picker({
  value,
  onValueChange,
  options,
  ariaLabel,
  placeholder,
  disabled,
  emptyValue,
  emptyLabel,
  className,
}: PickerProps) {
  return (
    <RadixSelect.Root value={value ?? undefined} onValueChange={onValueChange} disabled={disabled}>
      <RadixSelect.Trigger
        aria-label={ariaLabel}
        className={cn(
          'inline-flex h-8 items-center justify-between gap-2 rounded-ctl border border-line bg-white px-2.5 text-[12px] text-ink transition-colors duration-100 hover:border-line-strong data-[placeholder]:text-ink-3 disabled:cursor-not-allowed disabled:opacity-45',
          '[&>span]:min-w-0 [&>span]:truncate',
          className ?? 'w-[248px]',
          FOCUS_RING,
        )}
      >
        <RadixSelect.Value placeholder={placeholder} />
        <RadixSelect.Icon asChild>
          <ChevronDown className="h-3.5 w-3.5 shrink-0 text-ink-3" strokeWidth={1.75} />
        </RadixSelect.Icon>
      </RadixSelect.Trigger>
      <RadixSelect.Portal>
        <RadixSelect.Content
          position="popper"
          sideOffset={4}
          className="z-30 max-h-[288px] min-w-[var(--radix-select-trigger-width)] overflow-hidden rounded-card border border-line-strong bg-white shadow-[0_12px_32px_-12px_rgba(24,24,27,0.28)]"
        >
          <RadixSelect.Viewport className="p-1">
            {emptyValue !== undefined && (
              <PickerItem value={emptyValue} label={emptyLabel ?? '不使用'} />
            )}
            {options.map((option) => (
              <PickerItem key={option.value} {...option} />
            ))}
          </RadixSelect.Viewport>
        </RadixSelect.Content>
      </RadixSelect.Portal>
    </RadixSelect.Root>
  );
}
