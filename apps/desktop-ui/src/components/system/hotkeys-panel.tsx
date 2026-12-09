import { useState } from 'react';
import { Keyboard, Pencil } from 'lucide-react';
import { HotkeyCaps } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Surface } from '@/components/ui/panel';
import { Tooltip } from '@/components/ui/tooltip';
import { HotkeyDialog } from '@/components/shared/hotkey-dialog';
import { cn } from '@/lib/cn';
import type { HotkeyBinding } from '@/ipc/protocol';
import { setGlobalHotkey } from '@/store/engine-actions';
import { GLOBAL_HOTKEY_SLOTS } from '@/store/hotkeys';
import { selectSnapshot, useEngine } from '@/store/use-engine';

export function HotkeysPanel() {
  const snapshot = useEngine(selectSnapshot);
  const [target, setTarget] = useState<HotkeyBinding | null>(null);
  if (snapshot === null) return null;

  if (!snapshot.capabilities.hotkeys) {
    return (
      <Surface className="flex items-center gap-2.5 px-3.5 py-3">
        <Keyboard className="h-3.5 w-3.5 shrink-0 text-ink-3" strokeWidth={1.75} />
        <div className="min-w-0">
          <div className="text-[11px] font-medium text-ink">全局热键</div>
          <div className="mt-0.5 truncate text-[10px] text-ink-3">引擎接入后即可在游戏内盲操</div>
        </div>
      </Surface>
    );
  }

  return (
    <>
      <Surface className="p-3.5">
        <div className="flex items-center justify-between gap-3 border-b border-line pb-2.5">
          <div className="flex items-center gap-2">
            <Keyboard className="h-3.5 w-3.5 text-ink-3" strokeWidth={1.75} />
            <span className="text-[11px] font-semibold text-ink-2">全局热键</span>
          </div>
          <span className="text-[9px] text-ink-3">游戏内盲操 · 切换有提示音</span>
        </div>
        <div className="divide-y divide-line">
          {GLOBAL_HOTKEY_SLOTS.map((slot) => {
            const binding = snapshot.hotkeys.find((item) => item.action === slot.action);
            return (
              <div key={slot.action} className="flex items-center justify-between gap-3 py-2 first:pt-2.5 last:pb-0.5">
                <div className="min-w-0">
                  <div className="text-[11px] text-ink">{slot.label}</div>
                  <div className="mt-0.5 truncate text-[9px] text-ink-3">{slot.hint}</div>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <span className={cn('rounded-badge border border-line px-1.5 py-1', binding?.accelerator ? 'bg-panel' : 'bg-raised')}>
                    <HotkeyCaps accelerator={binding?.accelerator ?? ''} size="sm" />
                  </span>
                  <Tooltip label="点击录入新的按键组合" side="top">
                    <Button
                      variant="ghost"
                      className="h-6 w-6 px-0"
                      aria-label={`录入${slot.label}热键`}
                      onClick={() =>
                        setTarget({ action: slot.action, accelerator: binding?.accelerator ?? '', voice_id: null })
                      }
                    >
                      <Pencil className="h-3 w-3" strokeWidth={1.75} />
                    </Button>
                  </Tooltip>
                </div>
              </div>
            );
          })}
        </div>
      </Surface>

      <HotkeyDialog
        open={target !== null}
        onOpenChange={(open) => {
          if (!open) setTarget(null);
        }}
        self={target}
        bindings={snapshot.hotkeys}
        voices={snapshot.voices}
        onSave={(accelerator) => {
          const self = target;
          setTarget(null);
          if (self !== null) void setGlobalHotkey(self.action, accelerator);
        }}
      />
    </>
  );
}
