import { useEffect, useState } from 'react';
import { RotateCcw } from 'lucide-react';
import { Slider } from '@/components/ui/slider';
import { cn, FOCUS_RING } from '@/lib/cn';

export interface ParamSliderProps {
  label: string;
  hint: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format: (value: number) => string;
  origin?: 'start' | 'center';
  disabled?: boolean;
  /** Double-click the track or hit the reset icon to return here. */
  defaultValue?: number;
  onCommit: (value: number) => void;
  unit?: string;
}

/**
 * One physical fader channel: a large live readout, a wide track, and a
 * reset key. Values are only sent on release, so drags do not flood the pipe.
 */
export function ParamSlider({
  label,
  hint,
  value,
  min,
  max,
  step,
  format,
  origin = 'start',
  disabled = false,
  defaultValue = 0,
  onCommit,
  unit,
}: ParamSliderProps) {
  const [draft, setDraft] = useState(value);

  useEffect(() => {
    setDraft(value);
  }, [value]);

  const commit = (next: number) => {
    setDraft(next);
    onCommit(next);
  };

  const reset = () => {
    if (!disabled && draft !== defaultValue) commit(defaultValue);
  };

  return (
    <div
      data-disabled={disabled}
      className={cn(
        'group flex h-full min-w-0 flex-col justify-between gap-1.5 rounded-card border border-line bg-panel px-3 py-2',
        'shadow-[0_1px_2px_rgba(0,0,0,0.04)] transition-colors duration-100 hover:border-line-strong',
        'data-[disabled=true]:opacity-55',
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="truncate text-[11px] font-medium text-ink">{label}</div>
          <div className="mt-0.5 truncate text-[9px] leading-none text-ink-3">{hint}</div>
        </div>
        <button
          type="button"
          aria-label={`重置${label}`}
          title={`重置为 ${format(defaultValue)}`}
          onClick={reset}
          disabled={disabled || draft === defaultValue}
          className={cn(
            'inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-ink-3 opacity-0 transition-opacity duration-100 group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-raised hover:text-ink disabled:pointer-events-none disabled:opacity-0',
            FOCUS_RING,
          )}
        >
          <RotateCcw className="h-3 w-3" strokeWidth={1.75} />
        </button>
      </div>

      <div className="flex items-baseline gap-1">
        <span className="font-mono text-[22px] leading-none font-medium tracking-[-0.03em] text-ink tabular">
          {format(draft)}
        </span>
        {unit !== undefined && <span className="text-[9px] text-ink-3">{unit}</span>}
      </div>

      <div onDoubleClick={reset} title="双击归零" className="pt-0.5">
        <Slider
          value={draft}
          min={min}
          max={max}
          step={step}
          origin={origin}
          disabled={disabled}
          ariaLabel={label}
          onValueChange={setDraft}
          onValueCommit={commit}
        />
      </div>
    </div>
  );
}
