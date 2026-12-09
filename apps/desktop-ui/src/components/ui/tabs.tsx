import * as TabsPrimitive from '@radix-ui/react-tabs';
import type { ReactNode } from 'react';
import { cn, FOCUS_RING } from '@/lib/cn';

export const Tabs = TabsPrimitive.Root;

/** Compact segmented control; the navigation is a tool strip, not a web header. */
export function TabsList({ children }: { children: ReactNode }) {
  return (
    <TabsPrimitive.List className="inline-flex h-8 items-center rounded-full border border-line bg-raised p-0.5">
      {children}
    </TabsPrimitive.List>
  );
}

export function TabsTrigger({ value, children }: { value: string; children: ReactNode }) {
  return (
    <TabsPrimitive.Trigger
      value={value}
      className={cn(
        'relative inline-flex h-7 items-center rounded-full px-3 text-[12px] font-medium whitespace-nowrap text-ink-3 transition-colors duration-100',
        'hover:text-ink data-[state=active]:bg-panel data-[state=active]:text-ink data-[state=active]:shadow-[0_1px_2px_rgba(24,24,27,0.06)]',
        FOCUS_RING,
      )}
    >
      {children}
    </TabsPrimitive.Trigger>
  );
}

export function TabsPanel({ value, children }: { value: string; children: ReactNode }) {
  return (
    <TabsPrimitive.Content value={value} className="flex min-h-full flex-col outline-none">
      {children}
    </TabsPrimitive.Content>
  );
}
