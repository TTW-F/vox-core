import { Check, MoreHorizontal } from 'lucide-react';
import { HotkeyCaps } from '@/components/ui/badge';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { cn, FOCUS_RING } from '@/lib/cn';
import { MODEL_LABELS, type VoiceAsset } from '@/ipc/protocol';
import { voicePalette } from '@/lib/voice-color';
import { VoiceBadge } from './voice-badge';
import { VoiceFingerprint } from './voice-fingerprint';

export interface VoiceCardProps {
  voice: VoiceAsset;
  active: boolean;
  hotkeysEnabled: boolean;
  onSelect: () => void;
  onRename: () => void;
  onBindHotkey: () => void;
  onDelete: () => void;
}

/**
 * A voice preset card, not a table row: a coloured waveform stage, one direct
 * name, a hotkey cap, and a coloured lower rail. The whole card is the target.
 */
export function VoiceCard({ voice, active, hotkeysEnabled, onSelect, onRename, onBindHotkey, onDelete }: VoiceCardProps) {
  const palette = voicePalette(voice.voice_id, voice.display_name);

  return (
    <div
      role="group"
      data-active={active}
      title={`音色引擎：${MODEL_LABELS[voice.model_kind]}`}
      className={cn(
        'group relative flex h-[176px] flex-col overflow-hidden rounded-card border bg-panel',
        'border-line shadow-[0_1px_3px_rgba(0,0,0,0.05)] transition-all duration-100',
        'hover:-translate-y-0.5 hover:border-line-strong hover:shadow-[0_6px_16px_-10px_rgba(24,24,27,0.35)]',
        'data-[active=true]:border-signal/60 data-[active=true]:bg-signal-soft',
      )}
    >
      <button
        type="button"
        onClick={onSelect}
        aria-pressed={active}
        aria-label={`使用音色 ${voice.display_name}`}
        className={cn('absolute inset-0 rounded-card', FOCUS_RING)}
      />

      <div className="pointer-events-none relative flex h-full flex-col gap-2.5 p-3.5">
        <div className="flex items-start gap-2.5 pr-6">
          <VoiceBadge voiceId={voice.voice_id} displayName={voice.display_name} />
          <div className="min-w-0 flex-1 pt-0.5">
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="truncate text-[13px] leading-4 font-semibold text-ink">{voice.display_name}</span>
              {active && <Check className="h-3 w-3 shrink-0 text-signal" strokeWidth={2.5} />}
            </div>
            <div className="mt-1 flex items-center gap-1.5">
              <span className={cn('h-1.5 w-1.5 shrink-0 rounded-full', active ? 'bg-signal' : 'bg-ink-3')} />
              <span className="text-[9px] leading-none tracking-[0.03em] text-ink-3">
                {voice.built_in ? '内置音色' : '我的克隆'}
              </span>
            </div>
          </div>
        </div>

        <div
          className={cn(
            'flex flex-1 items-center overflow-hidden rounded-ctl border px-3',
            active ? 'border-signal/25 bg-panel/70' : 'border-line bg-raised',
          )}
        >
          <VoiceFingerprint
            voiceId={voice.voice_id}
            active={active}
            color={palette.ink}
            height={62}
            bars={36}
            live={active}
            className="w-full"
          />
        </div>

        <div className="flex items-center justify-between gap-2">
          <span className="truncate text-[10px] text-ink-3">
            {voice.reference_seconds !== null ? `参考 ${voice.reference_seconds.toFixed(1)}s` : '系统音色'}
          </span>
          <span className="rounded-badge border border-line bg-panel px-1 py-0.5">
            <HotkeyCaps accelerator={voice.hotkey ?? ''} size="sm" />
          </span>
        </div>
      </div>

      <span
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 bottom-0 h-[2px]"
        style={{ backgroundColor: active ? '#f97316' : palette.ink, opacity: active ? 1 : 0.55 }}
      />

      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            aria-label={`${voice.display_name} 的更多操作`}
            className={cn(
              'absolute top-2.5 right-2.5 z-10 inline-flex h-6 w-6 items-center justify-center rounded-ctl text-ink-3 opacity-0 transition-opacity duration-100 hover:bg-overlay hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100 group-hover:opacity-100',
              FOCUS_RING,
            )}
          >
            <MoreHorizontal className="h-3.5 w-3.5" strokeWidth={1.75} />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem onSelect={onRename}>重命名</DropdownMenuItem>
          <DropdownMenuItem disabled={!hotkeysEnabled} onSelect={onBindHotkey}>绑定热键</DropdownMenuItem>
          <DropdownMenuItem tone="danger" disabled={voice.built_in} onSelect={onDelete}>
            删除
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
