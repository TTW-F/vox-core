import { Switch } from '@/components/ui/switch';
import { cn } from '@/lib/cn';

export interface ToggleRowProps {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}

/** A pressable hardware channel switch, not a settings form row. */
export function ToggleRow({ label, hint, checked, onChange, disabled }: ToggleRowProps) {
  return (
    <div
      data-checked={checked}
      className={cn(
        'flex min-w-0 items-center justify-between gap-3 rounded-card border bg-panel px-3 py-2',
        'shadow-[0_1px_2px_rgba(0,0,0,0.04)] transition-colors duration-100 hover:border-line-strong',
        'data-[checked=true]:border-signal/30 data-[checked=true]:bg-signal-soft',
        disabled && 'opacity-50',
      )}
    >
      <div className="flex min-w-0 items-start gap-2">
        <span
          className={cn(
            'mt-1 h-1.5 w-1.5 shrink-0 rounded-full border border-line-strong bg-raised transition-colors duration-100',
            checked && 'border-signal/50 bg-signal',
          )}
          aria-hidden="true"
        />
        <div className="min-w-0">
          <div className="truncate text-[11px] font-medium text-ink">{label}</div>
          <div className="mt-0.5 hidden text-[10px] leading-snug text-ink-3 min-[860px]:block">{hint}</div>
        </div>
      </div>
      <Switch
        checked={checked}
        onCheckedChange={onChange}
        disabled={disabled}
        ariaLabel={label}
        size="sm"
        tone={checked ? 'signal' : 'graphite'}
      />
    </div>
  );
}
