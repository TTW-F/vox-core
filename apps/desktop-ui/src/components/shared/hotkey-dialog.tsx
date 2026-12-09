import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '@/components/ui/button';
import { HotkeyCaps } from '@/components/ui/badge';
import { Modal } from '@/components/ui/dialog';
import { cn, FOCUS_RING } from '@/lib/cn';
import { hotkeyFromEvent } from '@/lib/format';
import type { HotkeyBinding, VoiceAsset } from '@/ipc/protocol';
import { findConflict } from '@/store/hotkeys';

export interface HotkeyDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The binding being edited; null closes the dialog. */
  self: HotkeyBinding | null;
  bindings: HotkeyBinding[];
  voices: VoiceAsset[];
  onSave: (accelerator: string) => void;
}

export function HotkeyDialog({ open, onOpenChange, self, bindings, voices, onSave }: HotkeyDialogProps) {
  const [captured, setCaptured] = useState<string | null>(null);
  const captureRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    setCaptured(null);
    captureRef.current?.focus();
  }, [open, self]);

  const conflict =
    self !== null && captured !== null ? findConflict(bindings, captured, self, voices) : null;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Tab' || event.key === 'Escape') return;
    const accelerator = hotkeyFromEvent(event);
    event.preventDefault();
    if (accelerator !== null) setCaptured(accelerator);
  };

  return (
    <Modal
      open={open}
      onOpenChange={onOpenChange}
      title="录入全局热键"
      description="须包含 Ctrl / Alt / Shift，避免抢占游戏按键"
      width="sm"
      footer={
        <>
          <Button
            variant="ghost"
            className="mr-auto"
            disabled={self === null || self.accelerator === ''}
            onClick={() => onSave('')}
          >
            清除绑定
          </Button>
          <Button variant="secondary" onClick={() => onOpenChange(false)}>
            取消
          </Button>
          <Button
            variant="primary"
            className="w-[72px]"
            disabled={captured === null || conflict !== null}
            onClick={() => {
              if (captured !== null) onSave(captured);
            }}
          >
            保存
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2">
        <div
          ref={captureRef}
          tabIndex={0}
          role="textbox"
          aria-label="按下组合键"
          onKeyDown={handleKeyDown}
          className={cn(
            'flex h-16 items-center justify-center rounded-card border border-dashed border-line-strong bg-panel',
            FOCUS_RING,
          )}
        >
          {captured === null ? (
            <span className="text-[12px] text-ink-3">点这里，然后按下组合键</span>
          ) : (
            <HotkeyCaps accelerator={captured} />
          )}
        </div>
        <div className="flex items-center justify-between text-[11px]">
          <span className="text-ink-3">当前绑定</span>
          <HotkeyCaps accelerator={self?.accelerator ?? ''} />
        </div>
        {conflict !== null && (
          <p className="text-[12px] text-danger">该组合键已用于「{conflict}」</p>
        )}
      </div>
    </Modal>
  );
}
