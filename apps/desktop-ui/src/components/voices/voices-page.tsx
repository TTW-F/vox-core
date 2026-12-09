import { useState } from 'react';
import { AudioWaveform, Plus, Search } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { ConfirmDialog } from '@/components/ui/alert-dialog';
import { Input } from '@/components/ui/input';
import { Tooltip } from '@/components/ui/tooltip';
import { cn, FOCUS_RING } from '@/lib/cn';
import type { VoiceAsset } from '@/ipc/protocol';
import { runCommand, setVoiceHotkey } from '@/store/engine-actions';
import { pushToast } from '@/store/toast-store';
import { selectSnapshot, useEngine } from '@/store/use-engine';
import { HotkeyDialog } from '@/components/shared/hotkey-dialog';
import { ImportVoiceDialog } from './import-voice-dialog';
import { RenameVoiceDialog } from './rename-voice-dialog';
import { VoiceCard } from './voice-card';
import { VoiceInputStrip } from './voice-input-strip';

type VoiceFilter = 'all' | 'builtin' | 'clone';

const FILTERS: { value: VoiceFilter; label: string }[] = [
  { value: 'all', label: '全部' },
  { value: 'builtin', label: '内置' },
  { value: 'clone', label: '我的克隆' },
];

function matchesFilter(voice: VoiceAsset, filter: VoiceFilter): boolean {
  if (filter === 'all') return true;
  return filter === 'builtin' ? voice.built_in : !voice.built_in;
}

/** Honest empty state: no invented voice cards, just the real pipeline status. */
function EmptyRack({ dspReady, aiReady, importReady }: { dspReady: boolean; aiReady: boolean; importReady: boolean }) {
  return (
    <div className="relative flex min-h-[calc(100vh-250px)] flex-1 items-center justify-center overflow-hidden rounded-card border border-dashed border-line-strong bg-panel px-6 py-10 shadow-[0_1px_3px_rgba(0,0,0,0.05)]">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-10 top-1/2 flex -translate-y-1/2 items-center justify-between opacity-[0.12]"
      >
        {Array.from({ length: 22 }, (_, index) => (
          <span
            key={index}
            className="w-[3px] rounded-full bg-signal"
            style={{ height: `${18 + Math.round(Math.abs(Math.sin(index * 1.7)) * 64)}px` }}
          />
        ))}
      </div>

      <div className="relative flex max-w-[380px] flex-col items-center text-center">
        <span className="flex h-12 w-12 items-center justify-center rounded-full border border-signal/25 bg-signal-soft text-signal">
          <AudioWaveform className="h-6 w-6" strokeWidth={1.6} />
        </span>
        <p className="mt-4 text-[15px] font-semibold tracking-[-0.01em] text-ink">音色库正在准备中</p>
        <p className="mt-1.5 text-[12px] leading-relaxed text-ink-2">
          内置与克隆音色会在引擎接通后出现在这里。现在先保持原声直通，开黑不受影响。
        </p>
        <div className="mt-4 flex flex-wrap items-center justify-center gap-1.5 text-[10px] text-ink-3">
          <span className="inline-flex items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
            <span className={cn('h-1.5 w-1.5 rounded-full', dspReady ? 'bg-ok' : 'bg-ink-3')} />
            麦克风直通
          </span>
          <span className="inline-flex items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
            <span className={cn('h-1.5 w-1.5 rounded-full', aiReady ? 'bg-ok' : 'bg-ink-3')} />
            变声引擎
          </span>
          <span className="inline-flex items-center gap-1.5 rounded-badge border border-line bg-raised px-2 py-1">
            <span className={cn('h-1.5 w-1.5 rounded-full', importReady ? 'bg-ok' : 'bg-ink-3')} />
            音色克隆
          </span>
        </div>
      </div>
    </div>
  );
}

export function VoicesPage() {
  const snapshot = useEngine(selectSnapshot);
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<VoiceFilter>('all');
  const [importOpen, setImportOpen] = useState(false);
  const [renameTarget, setRenameTarget] = useState<VoiceAsset | null>(null);
  const [hotkeyTarget, setHotkeyTarget] = useState<VoiceAsset | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<VoiceAsset | null>(null);

  if (snapshot === null) return null;

  const needle = query.trim().toLowerCase();
  const voices = snapshot.voices.filter((voice) => {
    const matchesQuery =
      needle === '' ||
      voice.display_name.toLowerCase().includes(needle) ||
      voice.voice_id.toLowerCase().includes(needle);
    return matchesFilter(voice, filter) && matchesQuery;
  });

  const selectVoice = (voice: VoiceAsset) => {
    if (voice.voice_id === snapshot.active_voice_id) return;
    void runCommand({ op: 'SelectVoice', voice_id: voice.voice_id }, (state) => ({
      ...state,
      active_voice_id: voice.voice_id,
      inference: { ...state.inference, model: voice.model_kind },
    }));
  };

  const saveHotkey = (accelerator: string) => {
    const voice = hotkeyTarget;
    setHotkeyTarget(null);
    if (voice !== null) void setVoiceHotkey(voice.voice_id, accelerator);
  };

  const deleteVoice = async () => {
    const voice = deleteTarget;
    setDeleteTarget(null);
    if (voice === null) return;
    const ok = await runCommand({ op: 'DeleteVoice', voice_id: voice.voice_id });
    if (ok) pushToast({ tone: 'ok', title: `已删除「${voice.display_name}」` });
  };

  return (
    <div className="flex min-h-full flex-1 flex-col gap-3">
      {/* One compact tool strip; page identity already lives in the top navigation. */}
      <div className="flex shrink-0 flex-wrap items-center gap-2 rounded-card border border-line bg-panel px-3 py-2 shadow-[0_1px_2px_rgba(0,0,0,0.04)]">
        <div className="relative w-[178px] shrink-0">
          <Search
            className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-ink-3"
            strokeWidth={1.75}
          />
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索音色"
            aria-label="搜索音色"
            disabled={snapshot.voices.length === 0}
            className="h-7 pl-8 text-[12px]"
          />
        </div>

        <div className="flex h-7 shrink-0 items-center gap-0.5 rounded-ctl bg-raised p-0.5" role="group" aria-label="音色来源筛选">
          {FILTERS.map((item) => (
            <button
              key={item.value}
              type="button"
              aria-pressed={filter === item.value}
              onClick={() => setFilter(item.value)}
              className={cn(
                'h-6 rounded-[4px] px-2.5 text-[11px] whitespace-nowrap transition-colors duration-100',
                filter === item.value
                  ? 'bg-panel font-medium text-ink shadow-[0_1px_2px_rgba(24,24,27,0.06)]'
                  : 'text-ink-2 hover:text-ink',
                FOCUS_RING,
              )}
            >
              {item.label}
            </button>
          ))}
        </div>

        <span className="hidden text-[10px] whitespace-nowrap text-ink-3 sm:inline">
          {voices.length} / {snapshot.voices.length}
        </span>

        <Tooltip
          label={
            snapshot.capabilities.voice_import
              ? '导入参考音频并提取音色'
              : '音色克隆尚未接入，当前无法导入'
          }
          side="bottom"
        >
          <span className="ml-auto inline-flex">
            <Button
              variant="primary"
              className="h-7 px-2.5 text-[12px]"
              disabled={!snapshot.capabilities.voice_import}
              onClick={() => setImportOpen(true)}
            >
              <Plus className="h-3 w-3" strokeWidth={2.2} />
              克隆新音色
            </Button>
          </span>
        </Tooltip>
      </div>

      {snapshot.voices.length > 0 && <VoiceInputStrip active={snapshot.run_state === 'Running'} />}

      {snapshot.voices.length === 0 ? (
        <EmptyRack
          dspReady={snapshot.capabilities.dsp_passthrough}
          aiReady={snapshot.capabilities.ai_voice}
          importReady={snapshot.capabilities.voice_import}
        />
      ) : voices.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 rounded-card border border-dashed border-line bg-panel text-center">
          <p className="text-[13px] text-ink-2">没有匹配的音色</p>
          <Button
            variant="secondary"
            onClick={() => {
              setQuery('');
              setFilter('all');
            }}
          >
            清除筛选
          </Button>
        </div>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(195px,1fr))] gap-2.5">
          {voices.map((voice) => (
            <VoiceCard
              key={voice.voice_id}
              voice={voice}
              active={voice.voice_id === snapshot.active_voice_id}
              hotkeysEnabled={snapshot.capabilities.hotkeys}
              onSelect={() => selectVoice(voice)}
              onRename={() => setRenameTarget(voice)}
              onBindHotkey={() => setHotkeyTarget(voice)}
              onDelete={() => setDeleteTarget(voice)}
            />
          ))}
        </div>
      )}

      <div className="shrink-0">
        <ImportVoiceDialog open={importOpen} onOpenChange={setImportOpen} />
      </div>

      <RenameVoiceDialog voice={renameTarget} onClose={() => setRenameTarget(null)} />
      <HotkeyDialog
        open={hotkeyTarget !== null}
        onOpenChange={(open) => {
          if (!open) setHotkeyTarget(null);
        }}
        self={
          hotkeyTarget === null
            ? null
            : {
                action: 'SelectVoice',
                accelerator: hotkeyTarget.hotkey ?? '',
                voice_id: hotkeyTarget.voice_id,
              }
        }
        bindings={snapshot.hotkeys}
        voices={snapshot.voices}
        onSave={saveHotkey}
      />
      <ConfirmDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
        title="删除这个音色？"
        description={`「${deleteTarget?.display_name ?? ''}」的参考音频和提取结果会一起删除，无法撤销。`}
        confirmLabel="删除"
        onConfirm={() => void deleteVoice()}
      />
    </div>
  );
}
