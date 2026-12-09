import { DeviceRouting } from './device-routing';
import { HotkeysPanel } from './hotkeys-panel';
import { PerfPanel } from './perf-panel';
import { SignalScope } from './signal-scope';

/**
 * Device and performance: the physical signal path first, then the redline
 * status you glance at mid-match, then hotkeys. Engineering detail is folded
 * away by default.
 */
export function SystemPage() {
  return (
    <div className="flex min-h-full flex-col gap-3">
      <div className="flex shrink-0">
        <DeviceRouting />
      </div>
      <div className="grid shrink-0 grid-cols-1 items-start gap-3 min-[760px]:grid-cols-2">
        <PerfPanel />
        <HotkeysPanel />
      </div>
      <SignalScope />
    </div>
  );
}
